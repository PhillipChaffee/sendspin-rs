// ABOUTME: Sync correction planner for drop/insert cadence, plus the
// ABOUTME: measurement filter and engage gate that keep it off phantom errors

use std::time::{Duration, Instant};

/// Correction schedule for drop/insert cadence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CorrectionSchedule {
    /// Insert one frame every N frames (0 disables).
    pub insert_every_n_frames: u32,
    /// Drop one frame every N frames (0 disables).
    pub drop_every_n_frames: u32,
    /// True when re-anchoring is required.
    pub reanchor: bool,
}

impl CorrectionSchedule {
    /// True when any correction (insert, drop, or reanchor) is active.
    pub fn is_correcting(&self) -> bool {
        self.insert_every_n_frames > 0 || self.drop_every_n_frames > 0 || self.reanchor
    }
}

/// Time after a disturbance by which the spec's steady state requires the
/// sync error back within ±1ms.
const STEADY_STATE_DEADLINE: Duration = Duration::from_secs(10);

/// Part of [`STEADY_STATE_DEADLINE`] left for soft correction once the error
/// window and engage streak have seen an error, keeping half a second spare.
pub(crate) const SOFT_CORRECTION_BUDGET: Duration = STEADY_STATE_DEADLINE
    .saturating_sub(SYNC_ERROR_WINDOW_DURATION)
    .saturating_sub(ENGAGE_STREAK_DURATION)
    .saturating_sub(Duration::from_millis(500));

/// Error a correction racing [`SOFT_CORRECTION_BUDGET`] aims for, half the
/// ±1ms steady-state bound.
pub(crate) const SOFT_CORRECTION_TARGET_US: i64 = 500;

/// Planner that converts sync error into a correction schedule.
///
/// Uses hysteresis to prevent oscillation at the deadband boundary:
/// correction engages at `engage_us` and disengages at `deadband_us`.
#[derive(Debug, Clone, Copy)]
pub struct CorrectionPlanner {
    deadband_us: i64,
    engage_us: i64,
    target_seconds: f64,
    max_speed_correction: f64,
}

impl CorrectionPlanner {
    /// Create a planner with default thresholds.
    pub fn new() -> Self {
        Self {
            deadband_us: 100,
            engage_us: 300,
            target_seconds: 2.0,
            // Under the spec's 0.5% so that any 150ms window, which can hold
            // one correction more than the average rate, stays within it.
            max_speed_correction: 0.0045,
        }
    }

    /// Largest error the speed cap can soft-correct within `time`.
    pub(crate) fn max_soft_correction_us(&self, time: Duration) -> i64 {
        (self.max_speed_correction * time.as_secs_f64() * 1_000_000.0) as i64
    }

    /// Plan a correction schedule from sync error and sample rate.
    ///
    /// `error_us` is the sync error in microseconds (positive = ahead, negative = behind).
    /// `currently_correcting` controls hysteresis: when already correcting, the lower
    /// deadband threshold is used instead of the engage threshold.
    pub fn plan(
        &self,
        error_us: i64,
        sample_rate: u32,
        currently_correcting: bool,
    ) -> CorrectionSchedule {
        self.plan_within(
            error_us,
            sample_rate,
            currently_correcting,
            SOFT_CORRECTION_BUDGET,
        )
    }

    /// Like [`plan`](Self::plan), but fast enough to bring the error within
    /// [`SOFT_CORRECTION_TARGET_US`] by the end of `remaining`.
    pub(crate) fn plan_within(
        &self,
        error_us: i64,
        sample_rate: u32,
        currently_correcting: bool,
        remaining: Duration,
    ) -> CorrectionSchedule {
        let abs_error = error_us.saturating_abs();

        // Hysteresis: use lower threshold to keep correcting, higher to start.
        let threshold = if currently_correcting {
            self.deadband_us
        } else {
            self.engage_us
        };

        if abs_error <= threshold {
            return CorrectionSchedule {
                insert_every_n_frames: 0,
                drop_every_n_frames: 0,
                reanchor: false,
            };
        }

        if abs_error >= self.max_soft_correction_us(SOFT_CORRECTION_BUDGET) {
            return CorrectionSchedule {
                insert_every_n_frames: 0,
                drop_every_n_frames: 0,
                reanchor: true,
            };
        }

        let sample_rate_f = sample_rate as f64;
        let frames_error = (error_us as f64 * sample_rate_f) / 1_000_000.0;
        let desired_corrections_per_sec = frames_error.abs() / self.target_seconds;
        let excess_us = abs_error - SOFT_CORRECTION_TARGET_US;
        let deadline_corrections_per_sec = if excess_us > 0 {
            excess_us as f64 * sample_rate_f / 1_000_000.0 / remaining.as_secs_f64()
        } else {
            0.0
        };
        let max_corrections_per_sec = sample_rate_f * self.max_speed_correction;
        let corrections_per_sec = desired_corrections_per_sec
            .max(deadline_corrections_per_sec)
            .min(max_corrections_per_sec);

        if corrections_per_sec <= 0.0 {
            return CorrectionSchedule {
                insert_every_n_frames: 0,
                drop_every_n_frames: 0,
                reanchor: false,
            };
        }

        let interval_frames = (sample_rate_f / corrections_per_sec).round() as u32;

        if error_us > 0 {
            CorrectionSchedule {
                insert_every_n_frames: 0,
                drop_every_n_frames: interval_frames.max(1),
                reanchor: false,
            }
        } else {
            CorrectionSchedule {
                insert_every_n_frames: interval_frames.max(1),
                drop_every_n_frames: 0,
                reanchor: false,
            }
        }
    }
}

impl Default for CorrectionPlanner {
    fn default() -> Self {
        Self::new()
    }
}

/// Measurements kept by [`SyncErrorFilter`]. 101 callbacks is ~1s at the
/// common 10ms WASAPI period (longer periods are cut at
/// [`SYNC_ERROR_WINDOW_DURATION`]): long enough that the
/// floor mode gets sampled even through dense flapping, short enough that a
/// real displacement reaches the output within about a second.
pub(crate) const SYNC_ERROR_WINDOW: usize = 101;

/// Longest span of [`SyncErrorFilter`]'s window, so a long callback period
/// does not delay a real displacement by several seconds.
pub(crate) const SYNC_ERROR_WINDOW_DURATION: Duration = Duration::from_secs(1);

/// Windowed minimum (floor tracker) over recent sync-error measurements.
///
/// Audio presentation timestamps are quantized to the engine period: under
/// scheduler jitter the wake-time padding snapshot jumps *up* by whole
/// periods (observed as a 2ms <-> 12ms alternation on shared-mode WASAPI)
/// while the endpoint FIFO plays gaplessly. The noise is one-sided — extra
/// queued padding can only make a reading later, never earlier — so the
/// window floor is the honest alignment estimate: it holds regardless of
/// which mode has the majority, so long as the floor mode is sampled at
/// least once per window. A real displacement (engine starvation inserting
/// silence, a cursor jump) shifts every reading *including the floor*, so it
/// still reaches the planner within one window.
///
/// The response is deliberately asymmetric: a drop in error propagates
/// immediately (a new low sample becomes the floor at once, so a running
/// correction converges without overshoot), while a rise propagates only
/// once the old floor ages out of the window — exactly the conservatism an
/// engage decision wants. Frames the player inserted or dropped shift the
/// stored readings with them, so its own corrections propagate at once in
/// both directions. A spuriously *low* outlier would bias toward
/// under-correction, the safe direction. The padding term never produces
/// one (padding cannot go below empty); the clock filter normally moves by
/// microseconds once settled, though an outlier time sample can still step
/// the estimate by low single-digit milliseconds in either direction — a
/// negative step costs at most one window of under-correction.
///
/// Allocation-free, O(window) scan per update; sized for the audio callback.
#[derive(Debug, Clone)]
pub(crate) struct SyncErrorFilter {
    samples: [i64; SYNC_ERROR_WINDOW],
    times: [Instant; SYNC_ERROR_WINDOW],
    len: usize,
    next: usize,
    first_at: Option<Instant>,
    warm: bool,
    corrected_us: f64,
}

impl SyncErrorFilter {
    /// Create an empty (cold) filter.
    pub fn new() -> Self {
        Self {
            samples: [0; SYNC_ERROR_WINDOW],
            times: [Instant::now(); SYNC_ERROR_WINDOW],
            len: 0,
            next: 0,
            first_at: None,
            warm: false,
            corrected_us: 0.0,
        }
    }

    /// Discard all samples, e.g. after a reanchor or playback reset made
    /// prior measurements meaningless.
    pub fn reset(&mut self) {
        self.len = 0;
        self.next = 0;
        self.first_at = None;
        self.warm = false;
        self.corrected_us = 0.0;
    }

    /// Record net frames the player inserted, negative for dropped frames.
    pub fn record_corrections(&mut self, frames: i64, sample_rate: u32) {
        self.corrected_us += frames as f64 * 1_000_000.0 / f64::from(sample_rate);
    }

    /// True once the window is fully populated or spans its full duration.
    /// A floor over a partial window is still returned by
    /// [`SyncErrorFilter::update`], but engage decisions should wait for
    /// warmth (see [`EngageGate`]).
    pub fn is_warm(&self) -> bool {
        self.warm
    }

    /// Record a raw error measurement (µs) and return the windowed minimum.
    pub fn update(&mut self, now: Instant, raw_error_us: i64) -> i64 {
        let corrected_us = self.corrected_us.round() as i64;
        self.samples[self.next] = raw_error_us - corrected_us;
        self.times[self.next] = now;
        self.next = (self.next + 1) % SYNC_ERROR_WINDOW;
        if self.len < SYNC_ERROR_WINDOW {
            self.len += 1;
        }
        let first_at = *self.first_at.get_or_insert(now);
        self.warm = self.len == SYNC_ERROR_WINDOW
            || now.saturating_duration_since(first_at) >= SYNC_ERROR_WINDOW_DURATION;
        // While filling, the live samples are the contiguous prefix
        // (next == len until the first wrap); afterwards the whole array.
        // Stale slots past `len` are never read. `len >= 1` here, so the
        // fold always sees at least one real sample.
        self.samples[..self.len]
            .iter()
            .zip(&self.times[..self.len])
            .filter(|(_, at)| now.saturating_duration_since(**at) < SYNC_ERROR_WINDOW_DURATION)
            .map(|(sample, _)| *sample)
            .fold(i64::MAX, i64::min)
            + corrected_us
    }
}

impl Default for SyncErrorFilter {
    fn default() -> Self {
        Self::new()
    }
}

/// Consecutive correcting plans required before a correction may engage from
/// idle: ~0.5s at a 10ms callback period. Filtered errors already move at
/// window timescale, so a genuine displacement holds the streak trivially;
/// the gate keeps engagement evidence-backed across filter resets and
/// warm-up, when the estimate is least trustworthy.
pub(crate) const ENGAGE_STREAK_PLANS: u32 = 50;

/// Streak span that also engages, so a long callback period waits no longer
/// than [`ENGAGE_STREAK_PLANS`] take at 10ms.
pub(crate) const ENGAGE_STREAK_DURATION: Duration = Duration::from_millis(500);

/// Gate between the planner and the applied schedule: an idle stream only
/// starts correcting after a sustained run of correcting plans over a warm
/// filter. Every engaged correction mutates real audio (dropped or repeated
/// frames are audible as ticks), so engagement must be evidence-backed;
/// disengagement and replanning of a running correction stay immediate
/// because stopping or retuning is never audible.
#[derive(Debug, Clone)]
pub(crate) struct EngageGate {
    streak: u32,
    streak_since: Option<Instant>,
}

impl EngageGate {
    /// Create a gate with no accumulated streak.
    pub fn new() -> Self {
        Self {
            streak: 0,
            streak_since: None,
        }
    }

    /// Clear the accumulated streak.
    pub fn reset(&mut self) {
        self.streak = 0;
        self.streak_since = None;
    }

    #[cfg(test)]
    pub(crate) fn pending_plans(&self) -> u32 {
        self.streak
    }

    /// Admit or suppress a planned schedule.
    ///
    /// `currently_correcting` is whether a correction episode is already
    /// running; `filter_warm` is whether the error filter window is fully
    /// populated. Reanchor plans skip the streak but wait for a warm filter,
    /// so a single reading carrying period noise cannot jump the cursor.
    pub fn admit(
        &mut self,
        now: Instant,
        planned: CorrectionSchedule,
        currently_correcting: bool,
        filter_warm: bool,
    ) -> CorrectionSchedule {
        if planned.reanchor {
            self.reset();
            return if filter_warm {
                planned
            } else {
                CorrectionSchedule::default()
            };
        }
        if currently_correcting || !planned.is_correcting() {
            self.reset();
            return planned;
        }
        self.streak = self.streak.saturating_add(1);
        let since = *self.streak_since.get_or_insert(now);
        if filter_warm
            && (self.streak >= ENGAGE_STREAK_PLANS
                || now.saturating_duration_since(since) >= ENGAGE_STREAK_DURATION)
        {
            planned
        } else {
            CorrectionSchedule::default()
        }
    }
}

impl Default for EngageGate {
    fn default() -> Self {
        Self::new()
    }
}

/// Observation window for the minimum reported output delay.
pub(crate) const OUTPUT_DELAY_SETTLE_WINDOW: Duration = Duration::from_millis(500);

/// Maximum range of window floors over the entire stability interval.
pub(crate) const OUTPUT_DELAY_SETTLE_TOLERANCE_US: u64 = 10_000;

/// Time required to confirm a baseline floor. Short cold-start plateaus must
/// not enable corrections before the output-delay estimate finishes relaxing.
pub(crate) const OUTPUT_DELAY_SETTLE_STABLE_DURATION: Duration = Duration::from_secs(2);

// One baseline window followed by the stability interval's comparison windows.
const OUTPUT_DELAY_SETTLE_FLOORS: usize = 1
    + (OUTPUT_DELAY_SETTLE_STABLE_DURATION.as_millis() / OUTPUT_DELAY_SETTLE_WINDOW.as_millis())
        as usize;

/// Uses monotonic-time windows so callback cadence cannot shorten settling.
/// Window minima ignore upward period flapping; their full range must fit the
/// tolerance so successive small steps cannot hide a ramp. Allocation-free.
#[derive(Debug, Clone)]
pub(crate) struct OutputDelaySettle {
    window_min_us: u64,
    window_started_at: Option<Instant>,
    last_observation_at: Option<Instant>,
    floors: [u64; OUTPUT_DELAY_SETTLE_FLOORS],
    floors_len: usize,
    next_floor: usize,
}

impl OutputDelaySettle {
    pub fn new() -> Self {
        Self {
            window_min_us: u64::MAX,
            window_started_at: None,
            last_observation_at: None,
            floors: [0; OUTPUT_DELAY_SETTLE_FLOORS],
            floors_len: 0,
            next_floor: 0,
        }
    }

    /// Forget retained delay measurements.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn is_settled(&self) -> bool {
        self.settled_floor_us().is_some()
    }

    /// The observed floor, available only after the stability interval agrees.
    /// Reanchors must use this floor rather than a possibly high callback sample.
    pub fn settled_floor_us(&self) -> Option<u64> {
        if self.floors_len < OUTPUT_DELAY_SETTLE_FLOORS {
            return None;
        }
        let min = *self.floors.iter().min().unwrap();
        let max = *self.floors.iter().max().unwrap();
        (max - min <= OUTPUT_DELAY_SETTLE_TOLERANCE_US).then_some(min)
    }

    /// Record one callback's output delay (µs). A gap of a full observation
    /// window invalidates the evidence: unobserved time is not stable time.
    pub fn update(&mut self, now: Instant, delay_us: u64) {
        if self
            .last_observation_at
            .is_some_and(|last| now.saturating_duration_since(last) >= OUTPUT_DELAY_SETTLE_WINDOW)
        {
            self.reset();
        }
        self.last_observation_at = Some(now);

        if let Some(start) = self.window_started_at {
            if now.saturating_duration_since(start) >= OUTPUT_DELAY_SETTLE_WINDOW {
                self.floors[self.next_floor] = self.window_min_us;
                self.next_floor = (self.next_floor + 1) % OUTPUT_DELAY_SETTLE_FLOORS;
                self.floors_len = (self.floors_len + 1).min(OUTPUT_DELAY_SETTLE_FLOORS);
                // Begin at the actual observation, not an earlier nominal
                // boundary: overshoot must never shorten the next window.
                self.window_started_at = Some(now);
                self.window_min_us = delay_us;
                return;
            }
        } else {
            self.window_started_at = Some(now);
        }
        self.window_min_us = self.window_min_us.min(delay_us);
    }
}

impl Default for OutputDelaySettle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
