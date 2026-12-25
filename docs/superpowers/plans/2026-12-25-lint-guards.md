# Lint Guards Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Before any lint fix, every risky line in shipped code is pinned by a test or proof that fails when the line's behaviour changes, or is listed as an accepted gap.

**Architecture:** Three kinds of guard. Tests of public behaviour go in `tests/`. Tests of crate-private functions go in `src/<module>/guards.rs` behind a two-line `#[cfg(test)] mod guards;`. Properties that must hold for every input go in `crates/sendspin-proofs/`, an ordinary workspace crate of opt-in Kani proofs that compiles three production files by path. Each guard is kept only after a planted fault makes it fail.

**Tech Stack:** Rust 1.98.0, `cargo test`, cargo-mutants 27.1.0, Kani 0.69.0 with CBMC 6.11.0, Python 3.11+ for the proof runner.

**Spec:** `docs/superpowers/specs/2026-12-25-lint-guards-design.md`

## Global Constraints

- Shipped behaviour does not change. The only edits to existing files under `src/` are the two test-only `mod guards` hooks in Tasks 2 and 6.
- Every test in this plan pins behaviour that exists today, so it passes on its first run. The red step is the planted fault. A guard that no planted fault can fail is not committed. Stop and report instead.
- Tests live in their own files, never beside the code they test.
- New lines are written to pass full-lint, which step 2 turns on for the whole tree. In practice that means no `unwrap`, `expect` or `panic!`, no `as` casts, a `//!` line at the top of each new test file, and comments that end in a full stop. This code passed the old fork check with zero findings before that check was removed.
- The library gains no dependency. The root `Cargo.toml` changes only in Task 7, by a `[workspace]` table that lists the proof crate.
- Search with `rg`, not `grep` or `find`.
- Work on branch `phillip/wonderful-lovelace-5dsotd`. Open a pull request only when the owner asks for one.
- Commit as the repository owner, with no agent attribution and no trailers. This machine's git identity is not the owner's, so every commit step copies the identity from the fork's own history with `git -c user.name=... -c user.email=...` as written in the step.
- Everything below was run in a scratch copy of commit `d9207fe`. Line numbers refer to that commit, and no commit since has touched `src/`. If a command's output differs from the expected output, stop and report rather than adjust the test.

## Review Focus

Five ways these guards could be weaker than they look. Each is pinned by a test in the task named.

1. **A value that rounds one way and truncates another.** A test on round numbers cannot tell `round` from a plain cast. Task 1 uses 666.67 frames, Task 2 uses 1,499.85 and 22.68 microseconds, Task 4 uses 22.68 and 2.60 microseconds, and Task 5 asserts that the quiet channel holds samples the two treat differently.
2. **Negative errors and instants in the past.** Sign bugs hide when only the positive side is tested. Tasks 1 and 2 assert both signs, and Task 3 has a separate test for a past instant.
3. **Both sides of an exact boundary.** Task 1 asserts 35,999 and 36,000 microseconds, Task 4 asserts a zero-length buffer and a trailing partial frame, and Task 6 runs from the lowest 24-bit value to the highest.
4. **Timing assertions that depend on machine load.** Task 3 brackets each result between two `Instant` readings taken around the call. There is no tolerance to tune and no sleep.
5. **A proof that passes without exercising anything.** Task 7 gives each proof reachability witnesses, the runner fails unless all seven are reached, and `test_verify.py` checks that the runner rejects partial reports and that a weakened contract changes the locked digest.

## File Structure

| File | Change | Holds |
| --- | --- | --- |
| `docs/superpowers/specs/2026-12-25-lint-guards-design.md` | Commit | The design this plan implements |
| `docs/superpowers/plans/2026-12-25-lint-guards.md` | Commit | This plan |
| `tests/sync_correction.rs` | Modify | Three planner tests through the public API |
| `src/audio/sync_correction.rs` | Modify, 4 lines | The `guards` hook |
| `src/audio/sync_correction/guards.rs` | Create | Four tests of crate-private planner and filter functions |
| `tests/raw_clock.rs` | Modify | Four clock bridge tests |
| `tests/audio_format.rs` | Create | Three frame duration tests |
| `tests/opus_decoder.rs` | Create | One Opus conversion test |
| `src/audio/decode/pcm.rs` | Modify, 2 lines | The `guards` hook |
| `src/audio/decode/pcm/guards.rs` | Create | One test over every 24-bit value |
| `Cargo.toml` | Modify, 3 lines | A `[workspace]` table with one member |
| `crates/sendspin-proofs/` | Create | `Cargo.toml`, `src/lib.rs`, `verify.py`, `test_verify.py`, `spec.lock`, `README.md` |
| `.github/workflows/kani.yml` | Create | The opt-in CI job |

---

### Task 0: Housekeeping

**Files:**
- None changed.

**Interfaces:**
- Consumes: nothing.
- Produces: a clean working tree for the tasks that follow.

- [x] **Step 1: Commit the design and this plan**

Done when the plan was written.

- [x] **Step 2: Remove the fork-only quality check**

Done in the commit `ci: remove the fork-only quality check`. It deleted `.github/fork/` and `.github/workflows/fork-quality.yml`. The repository's own workflows for formatting, Clippy, documentation and tests remain.

- [x] **Step 3: Confirm the starting point**

```bash
git branch --show-current && git status --short && ls .github
```

Expected: `phillip/wonderful-lovelace-5dsotd`, no status lines, then `workflows`.

---

### Task 1: Planner guards through the public API

**Files:**
- Modify: `tests/sync_correction.rs` (one line at the top, three tests at the end)

**Interfaces:**
- Consumes: `sendspin::audio::CorrectionPlanner::new() -> CorrectionPlanner`, `CorrectionPlanner::plan(&self, error_us: i64, sample_rate: u32, currently_correcting: bool) -> CorrectionSchedule`, and the public fields `insert_every_n_frames: u32`, `drop_every_n_frames: u32`, `reanchor: bool`.
- Produces: tests `plan_rounds_the_interval_to_the_nearest_frame`, `plan_caps_the_rate_at_the_speed_limit`, `plan_reanchors_from_exactly_the_soft_limit`.

- [x] **Step 1: Add the file description as the first line of `tests/sync_correction.rs`, followed by a blank line**

```rust
//! Correction schedules the planner gives for a sync error.
```

- [x] **Step 2: Append the three tests to the end of `tests/sync_correction.rs`**

```rust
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
fn plan_reanchors_from_exactly_the_soft_limit() {
    let planner = CorrectionPlanner::new();
    for sign in [1, -1] {
        let below = planner.plan(sign * 35_999, 48_000, false);
        assert!(!below.reanchor);
        assert_eq!(
            below.drop_every_n_frames.max(below.insert_every_n_frames),
            222
        );
        let at = planner.plan(sign * 36_000, 48_000, false);
        assert!(at.reanchor);
        assert_eq!((at.drop_every_n_frames, at.insert_every_n_frames), (0, 0));
    }
}
```

- [x] **Step 3: Run the tests and see them pass**

Run: `cargo test --all-features --test sync_correction`
Expected: `test result: ok. 7 passed; 0 failed`

- [x] **Step 4: Stage the file**

```bash
git add tests/sync_correction.rs
```

- [x] **Step 5: Plant each fault and see the guard fail**

Make one change at a time. After each run, restore the file before the next change.

| Change | Command | Test that must fail |
| --- | --- | --- |
| `src/audio/sync_correction.rs:144`: replace `(sample_rate_f / corrections_per_sec).round() as u32` with `(sample_rate_f / corrections_per_sec) as u32` | `cargo test --all-features --test sync_correction` | `plan_rounds_the_interval_to_the_nearest_frame` |
| `src/audio/sync_correction.rs:60`: replace `max_speed_correction: 0.0045,` with `max_speed_correction: 0.0055,` | `cargo test --all-features --test sync_correction` | `plan_caps_the_rate_at_the_speed_limit` and `plan_reanchors_from_exactly_the_soft_limit` |

Restore after each change.

```bash
git restore src/audio/sync_correction.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 6: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(audio): pin planner rounding, speed cap and reanchor threshold"
```

---

### Task 2: Guards for the crate-private planner and filter functions

**Files:**
- Modify: `src/audio/sync_correction.rs` (four lines before the existing `#[cfg(test)] mod tests`)
- Create: `src/audio/sync_correction/guards.rs`

**Interfaces:**
- Consumes: `CorrectionPlanner::plan_within(&self, error_us: i64, sample_rate: u32, currently_correcting: bool, remaining: Duration) -> CorrectionSchedule`, `CorrectionPlanner::max_soft_correction_us(&self, time: Duration) -> i64`, `SyncErrorFilter::new() -> Self`, `SyncErrorFilter::record_corrections(&mut self, frames: i64, sample_rate: u32)`, `SyncErrorFilter::update(&mut self, now: Instant, raw_error_us: i64) -> i64`. All are `pub(crate)` or on a `pub(crate)` type.
- Produces: module `audio::sync_correction::guards` with tests `deadline_sets_the_rate_when_time_is_short`, `target_sets_the_rate_when_time_is_long`, `soft_cap_truncates_toward_zero`, `recorded_corrections_round_to_the_nearest_microsecond`.

- [x] **Step 1: Add the hook to `src/audio/sync_correction.rs`**

Insert these lines, followed by a blank line, directly above the existing `#[cfg(test)]` that precedes `mod tests {` near the end of the file.

```rust
// The explicit path lets crates/sendspin-proofs, which compiles this file by path, be formatted.
#[cfg(test)]
#[path = "sync_correction/guards.rs"]
mod guards;
```

The `#[path]` line is needed. Task 7's crate loads this file by path, and without it `cargo fmt` looks for `guards.rs` in the wrong directory and fails.

- [x] **Step 2: Create `src/audio/sync_correction/guards.rs`**

```rust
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
```

- [x] **Step 3: Run the tests and see them pass**

Run: `cargo test --all-features --lib sync_correction::guards`
Expected: `test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 309 filtered out`

- [x] **Step 4: Stage the files**

```bash
git add src/audio/sync_correction.rs src/audio/sync_correction/guards.rs
```

- [x] **Step 5: Plant each fault and see the guard fail**

Make one change at a time. After each run, restore the file before the next change.

| Change | Command | Test that must fail |
| --- | --- | --- |
| `src/audio/sync_correction.rs:125`: replace `abs_error - SOFT_CORRECTION_TARGET_US` with `abs_error + SOFT_CORRECTION_TARGET_US` | `cargo test --all-features --lib sync_correction::guards` | `deadline_sets_the_rate_when_time_is_short` |
| `src/audio/sync_correction.rs:256`: replace `self.corrected_us.round() as i64` with `self.corrected_us as i64` | `cargo test --all-features --lib sync_correction::guards` | `recorded_corrections_round_to_the_nearest_microsecond` |
| `src/audio/sync_correction.rs:66`: replace `* 1_000_000.0) as i64` with `* 1_000_000.0).round() as i64` | `cargo test --all-features --lib sync_correction::guards` | `soft_cap_truncates_toward_zero` |
| `src/audio/sync_correction.rs:126`: replace `if excess_us > 0 {` with `if excess_us > 0 && !remaining.is_zero() {` | `cargo test --all-features --lib sync_correction::guards` | `speed_limit_sets_the_rate_when_no_time_is_left` |

Restore after each change.

```bash
git restore src/audio/sync_correction.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 6: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(audio): pin the deadline rate, soft cap and correction rounding"
```

---

### Task 3: Clock bridge guards

**Files:**
- Modify: `tests/raw_clock.rs` (one line at the top, one helper and four tests at the end)

**Interfaces:**
- Consumes: the `MockClock` already defined in `tests/raw_clock.rs` with `MockClock::new(initial: i64)` and `set(&self, micros: i64)`, the trait methods `Clock::micros_to_instant(&self, micros: i64) -> Option<Instant>` and `Clock::instant_to_micros(&self, instant: Instant) -> i64`, and `ClockSync::new(clock: Arc<dyn Clock>)`, `ClockSync::update(&mut self, t1: i64, t2: i64, t3: i64, t4: i64) -> bool`, `server_to_client_micros(&self, server_micros: i64) -> Option<i64>`, `server_to_local_instant(&self, server_micros: i64) -> Option<Instant>`, `server_to_local_instant_with_latency(&self, server_micros: i64, output_latency_micros: u64) -> Option<Instant>`.
- Produces: tests `micros_to_instant_moves_by_the_requested_distance`, `instant_to_micros_counts_a_future_instant_forward`, `instant_to_micros_counts_a_past_instant_backward`, `synchronized_clock_maps_server_time_to_an_instant`.

- [x] **Step 1: Add the file description as the first line of `tests/raw_clock.rs`, followed by a blank line**

```rust
//! The clock trait, its bridge to `Instant` and clock sync over a mock clock.
```

- [x] **Step 2: Append the helper and the four tests to the end of `tests/raw_clock.rs`**

```rust
/// Whole microseconds in `duration`, as the clock counts them.
fn micros(duration: Duration) -> i64 {
    i64::try_from(duration.as_micros()).unwrap_or(i64::MAX)
}

#[test]
fn micros_to_instant_moves_by_the_requested_distance() {
    let clock = MockClock::new(1_000_000);
    let ahead = Duration::from_millis(500);
    let behind = Duration::from_millis(40);

    let before = Instant::now();
    let future = clock.micros_to_instant(1_500_000);
    let past = clock.micros_to_instant(960_000);
    let after = Instant::now();

    assert!(future.is_some_and(|at| before + ahead <= at && at <= after + ahead));
    assert!(past.is_some_and(|at| before <= at + behind && at + behind <= after));
}

#[test]
fn instant_to_micros_counts_a_future_instant_forward() {
    let clock = MockClock::new(1_000_000);
    let ahead = Duration::from_secs(2);

    let before = Instant::now();
    let got = clock.instant_to_micros(before + ahead);
    let elapsed = before.elapsed();

    assert!(got <= 1_000_000 + micros(ahead));
    assert!(got >= 1_000_000 + micros(ahead) - micros(elapsed) - 1);
}

#[test]
fn instant_to_micros_counts_a_past_instant_backward() {
    let clock = MockClock::new(1_000_000);
    let behind = Duration::from_millis(40);

    let before = Instant::now();
    let target = before.checked_sub(behind);
    let got = target.map(|at| clock.instant_to_micros(at));
    let elapsed = before.elapsed();

    assert!(got.is_some_and(|micros_now| micros_now <= 1_000_000 - micros(behind)));
    assert!(got.is_some_and(|micros_now| micros_now >= 1_000_000 - micros(behind + elapsed)));
}

#[test]
fn synchronized_clock_maps_server_time_to_an_instant() {
    let clock = Arc::new(MockClock::new(100_000));
    let shared: Arc<dyn Clock> = clock.clone();
    let mut sync = ClockSync::new(shared);
    // Two rounds that each measure the server 5_005 us ahead of this clock.
    sync.update(100_000, 105_100, 105_110, 100_200);
    sync.update(1_100_000, 1_105_100, 1_105_110, 1_100_200);
    clock.set(1_100_200);
    assert_eq!(sync.server_to_client_micros(1_605_200), Some(1_600_195));

    let ahead = Duration::from_micros(499_995);
    let before = Instant::now();
    let at = sync.server_to_local_instant(1_605_200);
    let with_latency = sync.server_to_local_instant_with_latency(1_605_200, 100_000);
    let after = Instant::now();

    assert!(at.is_some_and(|at| before + ahead <= at && at <= after + ahead));
    let early = Duration::from_micros(399_995);
    assert!(with_latency.is_some_and(|at| before + early <= at && at <= after + early));
}
```

- [x] **Step 3: Run the tests and see them pass**

Run: `cargo test --all-features --test raw_clock`
Expected: `test result: ok. 16 passed; 0 failed`

- [x] **Step 4: Stage the file**

```bash
git add tests/raw_clock.rs
```

- [x] **Step 5: Plant each fault and see the guard fail**

Make one change at a time. After each run, restore the file before the next change.

| Change | Command | Test that must fail |
| --- | --- | --- |
| `src/sync/raw_clock.rs:46`: replace `let delta = micros - now_micros;` with `let delta = micros / now_micros;` | `cargo test --all-features --test raw_clock` | `micros_to_instant_moves_by_the_requested_distance` |
| `src/sync/raw_clock.rs:67`: replace `if instant >= now_instant {` with `if instant < now_instant {` | `cargo test --all-features --test raw_clock` | `instant_to_micros_counts_a_future_instant_forward` and `instant_to_micros_counts_a_past_instant_backward` |
| `src/sync/raw_clock.rs:70`: replace `-(now_instant.duration_since(instant).as_micros() as i64)` with `(now_instant.duration_since(instant).as_micros() as i64)` | `cargo test --all-features --test raw_clock` | `instant_to_micros_counts_a_past_instant_backward` |
| `src/sync/raw_clock.rs:72`: replace `now_micros + delta` with `now_micros - delta` | `cargo test --all-features --test raw_clock` | `instant_to_micros_counts_a_future_instant_forward` |
| `src/sync/clock.rs:278`: replace `self.clock.micros_to_instant(client_micros)` with `None` | `cargo test --all-features --test raw_clock` | `synchronized_clock_maps_server_time_to_an_instant` |

Restore after each change.

```bash
git restore src/sync/raw_clock.rs src/sync/clock.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 6: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(sync): pin the direction and size of the clock bridge"
```

---

### Task 4: Frame duration guards

**Files:**
- Create: `tests/audio_format.rs`

**Interfaces:**
- Consumes: `sendspin::audio::AudioFormat` with public fields `codec: Codec`, `sample_rate: u32`, `channels: u8`, `bit_depth: u8`, `codec_header: Option<Vec<u8>>`, and `AudioFormat::duration_us(&self, num_samples: usize) -> i64`.
- Produces: tests `duration_rounds_to_the_nearest_microsecond`, `duration_matches_wide_arithmetic_for_every_short_buffer`, `duration_matches_wide_arithmetic_near_powers_of_two`.

- [x] **Step 1: Create `tests/audio_format.rs`**

```rust
//! Frame-count to duration conversion, checked against wide integer arithmetic.

use sendspin::audio::{AudioFormat, Codec};

const RATES: [u32; 15] = [
    8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400,
    192_000, 352_800, 384_000,
];

const fn format(sample_rate: u32, channels: u8) -> AudioFormat {
    AudioFormat {
        codec: Codec::Pcm,
        sample_rate,
        channels,
        bit_depth: 16,
        codec_header: None,
    }
}

/// True when `got` is `frames` seconds-per-rate in microseconds, rounded half up.
fn is_rounded_duration(got: i64, frames: usize, sample_rate: u32) -> bool {
    let (got, rate) = (i128::from(got), i128::from(sample_rate));
    let Ok(frames) = i128::try_from(frames) else {
        return false;
    };
    // `got` is the nearest whole microsecond when twice the error is within one frame period.
    let twice_error = 2 * (got * rate - frames * 1_000_000);
    -rate < twice_error && twice_error <= rate
}

#[test]
fn duration_rounds_to_the_nearest_microsecond() {
    // One 44.1 kHz frame is 22.68 us and three are 68.03 us.
    assert_eq!(format(44_100, 2).duration_us(2), 23);
    assert_eq!(format(44_100, 2).duration_us(6), 68);
    // One 384 kHz frame is 2.60 us and one 8 kHz frame is exactly 125 us.
    assert_eq!(format(384_000, 1).duration_us(1), 3);
    assert_eq!(format(8_000, 1).duration_us(1), 125);
    assert_eq!(format(48_000, 2).duration_us(0), 0);
    // A trailing partial frame does not count.
    assert_eq!(format(48_000, 2).duration_us(96_001), 1_000_000);
}

#[test]
fn duration_matches_wide_arithmetic_for_every_short_buffer() {
    for sample_rate in RATES {
        for channels in 1..=8_u8 {
            for frames in 0..=4_096_usize {
                let got = format(sample_rate, channels).duration_us(frames * usize::from(channels));
                assert!(
                    is_rounded_duration(got, frames, sample_rate),
                    "{frames} frames at {sample_rate} Hz gave {got}"
                );
            }
        }
    }
}

// Frame counts up to 2^40 need a 64-bit `usize`.
#[cfg(target_pointer_width = "64")]
#[test]
fn duration_matches_wide_arithmetic_near_powers_of_two() {
    for sample_rate in RATES {
        for shift in 12..=40_u32 {
            for frames in [(1_usize << shift) - 1, 1 << shift, (1 << shift) + 1] {
                let got = format(sample_rate, 1).duration_us(frames);
                assert!(
                    is_rounded_duration(got, frames, sample_rate),
                    "{frames} frames at {sample_rate} Hz gave {got}"
                );
            }
        }
    }
}
```

- [x] **Step 2: Run the tests and see them pass**

Run: `cargo test --all-features --test audio_format`
Expected: `test result: ok. 3 passed; 0 failed`

- [x] **Step 3: Stage the file**

```bash
git add tests/audio_format.rs
```

- [x] **Step 4: Plant each fault and see the guard fail**

Make one change at a time. After each run, restore the file before the next change.

| Change | Command | Test that must fail |
| --- | --- | --- |
| `src/audio/types.rs:51`: replace `* 1_000_000 + rate / 2) / rate` with `* 1_000_000 - rate / 2) / rate` | `cargo test --all-features --test audio_format` | All three tests |
| `src/audio/types.rs:51`: replace `* 1_000_000 + rate / 2) / rate` with `* 1_000_000 + rate % 2) / rate` | `cargo test --all-features --test audio_format` | All three tests |

Restore after each change.

```bash
git restore src/audio/types.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 5: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(audio): pin frame duration rounding against wide arithmetic"
```

---

### Task 5: Opus conversion guard

**Files:**
- Create: `tests/opus_decoder.rs`

**Interfaces:**
- Consumes: `sendspin::audio::decode::OpusDecoder::new(sample_rate: u32, channels: u8) -> Result<OpusDecoder, Error>`, `Decoder::decode(&self, data: &[u8]) -> Result<Arc<[i32]>, Error>`, and from the `opus-rs` crate the library already depends on, `opus_rs::OpusEncoder::new(48_000, 2, opus_rs::Application::Audio)`, its `bitrate_bps` field and `encode(&input, frame_size, &mut packet)`, and `opus_rs::OpusDecoder::new(48_000, 2)` with `decode(&packet, frame_size, &mut output)`.
- Produces: test `decoded_samples_match_the_reference_conversion`.

- [x] **Step 1: Create `tests/opus_decoder.rs`**

```rust
//! Opus decoder output, checked sample by sample against an independent conversion.

use sendspin::audio::decode::{Decoder, OpusDecoder};
use std::error::Error;
use std::f32::consts::TAU;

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

#[test]
fn decoded_samples_match_the_reference_conversion() -> Result<(), Box<dyn Error>> {
    let packet = tone_packet(0.5)?;

    let mut plain = opus_rs::OpusDecoder::new(48_000, CHANNELS)?;
    let mut floats = vec![0.0_f32; FRAME * CHANNELS];
    let frames = plain.decode(&packet, FRAME, &mut floats)?;
    floats.truncate(frames * CHANNELS);
    let got = OpusDecoder::new(48_000, 2)?.decode(&packet)?;

    assert_eq!(got.len(), FRAME * CHANNELS);
    for (index, (got, float)) in got.iter().zip(&floats).enumerate() {
        let want = reference_value(*float);
        assert!(
            (f64::from(*got) - want).abs() < 0.5,
            "sample {index}: {got} is not {want}"
        );
    }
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

    let mut plain = opus_rs::OpusDecoder::new(48_000, CHANNELS)?;
    let mut floats = vec![0.0_f32; FRAME * CHANNELS];
    let frames = plain.decode(&packet, FRAME, &mut floats)?;
    floats.truncate(frames * CHANNELS);
    let got = OpusDecoder::new(48_000, 2)?.decode(&packet)?;

    // The codec clips the tone to full scale, the values at which the
    // conversion has to saturate.
    assert!(floats.iter().filter(|sample| **sample >= 1.0).count() > 100);
    assert!(floats.iter().filter(|sample| **sample <= -1.0).count() > 100);
    for (index, (got, float)) in got.iter().zip(&floats).enumerate() {
        let want = reference_value(*float);
        assert!(
            (f64::from(*got) - want).abs() < 0.5,
            "sample {index}: {got} is not {want}"
        );
    }
    assert!(got.contains(&i32::MAX) && got.contains(&i32::MIN));
    Ok(())
}
```

- [x] **Step 2: Run the test and see it pass**

Run: `cargo test --all-features --test opus_decoder`
Expected: `test result: ok. 1 passed; 0 failed`

- [x] **Step 3: Stage the file**

```bash
git add tests/opus_decoder.rs
```

- [x] **Step 4: Plant each fault and see the guard fail**

Make one change at a time. After each run, restore the file before the next change.

| Change | Command | Test that must fail |
| --- | --- | --- |
| `src/audio/decode/opus.rs:104`: replace `clamp(-1.0, 1.0) * i32::MAX as f32` with `clamp(-1.0, 1.0) + i32::MAX as f32` | `cargo test --all-features --test opus_decoder` | `decoded_samples_match_the_reference_conversion` |
| `src/audio/decode/opus.rs:104`: replace `clamp(-1.0, 1.0) * i32::MAX as f32` with `clamp(-1.0, 1.0) / i32::MAX as f32` | `cargo test --all-features --test opus_decoder` | The same test |
| `src/audio/decode/opus.rs:104`: replace `sample.clamp(-1.0, 1.0)` with `sample.clamp(1.0, 1.0)` | `cargo test --all-features --test opus_decoder` | The same test |
| `src/audio/decode/opus.rs:104`: replace `as f32).round() as i32` with `as f32) as i32` | `cargo test --all-features --test opus_decoder` | The same test |
| `src/audio/decode/opus.rs:104`: replace `as f32).round() as i32` with `as f32).round() as i64 as i32` | `cargo test --all-features --test opus_decoder` | `full_scale_samples_saturate_at_the_integer_limits` |

Restore after each change.

```bash
git restore src/audio/decode/opus.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 5: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(audio): compare Opus output with an independent conversion"
```

---

### Task 6: Guard for the 24-bit sample conversion

**Files:**
- Modify: `src/audio/decode/pcm.rs` (two lines at the end of the file)
- Create: `src/audio/decode/pcm/guards.rs`

**Interfaces:**
- Consumes: the private trait `Conversion` in `src/audio/decode/pcm.rs` with `fn from_i24_le(bytes: [u8; 3]) -> Self` and `fn from_i24_be(bytes: [u8; 3]) -> Self`, implemented for `i32`.
- Produces: module `audio::decode::pcm::guards` with test `every_24_bit_value_survives_the_conversion`.

- [x] **Step 1: Add the hook as the last lines of `src/audio/decode/pcm.rs`, after a blank line**

```rust
#[cfg(test)]
mod guards;
```

- [x] **Step 2: Create `src/audio/decode/pcm/guards.rs`**

```rust
//! Guards for the 24-bit sample conversion, checked over every input.

use super::Conversion;

#[test]
fn every_24_bit_value_survives_the_conversion() {
    for value in -(1_i32 << 23)..(1 << 23) {
        // The low three bytes of an `i32` are its 24-bit two's complement form.
        let [low, mid, high, _] = value.to_le_bytes();
        assert_eq!(i32::from_i24_le([low, mid, high]), value);
        assert_eq!(i32::from_i24_be([high, mid, low]), value);
    }
}
```

- [x] **Step 3: Run the test and see it pass**

Run: `cargo test --all-features --lib pcm::guards`
Expected: `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 313 filtered out`

- [x] **Step 4: Stage the files**

```bash
git add src/audio/decode/pcm.rs src/audio/decode/pcm/guards.rs
```

- [x] **Step 5: Plant each fault and see the guard fail**

Make one change at a time. After each run, restore the file before the next change.

| Change | Command | Test that must fail |
| --- | --- | --- |
| `src/audio/decode/pcm.rs:128`: replace `0xFF000000u32` with `0xFE000000u32` | `cargo test --all-features --lib pcm::guards` | `every_24_bit_value_survives_the_conversion` |
| `src/audio/decode/pcm.rs:140`: replace `0x00800000` with `0x00400000` | `cargo test --all-features --lib pcm::guards` | The same test |

Restore after each change.

```bash
git restore src/audio/decode/pcm.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 6: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(audio): check the 24-bit conversion over every value"
```

---

### Task 7: The proof crate and its runner

**Files:**
- Modify: `Cargo.toml` (a `[workspace]` table above `[profile.release]`)
- Create: `crates/sendspin-proofs/Cargo.toml`
- Create: `crates/sendspin-proofs/src/lib.rs`
- Create: `crates/sendspin-proofs/verify.py`
- Create: `crates/sendspin-proofs/test_verify.py`
- Create: `crates/sendspin-proofs/spec.lock`

**Interfaces:**
- Consumes: `src/audio/gain.rs` (`GainRamp::new(sample_rate: u32, initial_gain: f32)`, `GainRamp::advance(&mut self, frames: usize, target: f32)`), `src/audio/sync_correction.rs` (`CorrectionPlanner::new()`, `plan`, `max_soft_correction_us`, `SOFT_CORRECTION_BUDGET`), `src/audio/types.rs` (`AudioFormat`, `Codec::Pcm`, `duration_us`), each compiled by path. The explicit `#[path]` on the hook from Task 2. Kani 0.69.0 installed as described in Step 1.
- Produces: workspace member `sendspin-proofs` with harnesses `duration_never_overflows`, `plan_never_exceeds_the_speed_limit`, `soft_limit_is_thirty_six_milliseconds`, `ramp_never_panics`, and the runner `python3 -B crates/sendspin-proofs/verify.py`, which Task 8 documents and Task 9 runs.

- [x] **Step 1: Check the verifier is installed**

```bash
cargo +1.98.0 kani --version
```

Expected: `Kani Rust Verifier 0.69.0 (cargo plugin)`, then `CBMC 6.11.0`. If the command is missing, install it.

```bash
rustup toolchain install 1.98.0 --profile minimal
cargo +1.98.0 install --locked kani-verifier --version 0.69.0
cargo +1.98.0 kani setup
```

- [x] **Step 2: Make the repository a workspace**

In the root `Cargo.toml`, insert these lines and a blank line directly above `[profile.release]`.

```toml
[workspace]
members = ["crates/sendspin-proofs"]
```

The root package stays the default member, so plain `cargo build` and `cargo test` behave as before.

- [x] **Step 3: Create `crates/sendspin-proofs/Cargo.toml`**

```toml
[package]
name = "sendspin-proofs"
version = "0.0.0"
edition = "2021"
publish = false

# The SDK's gain module logs. An ordinary build of this crate is empty and needs nothing.
[target.'cfg(kani)'.dependencies]
log = "0.4"

[lints.rust]
unexpected_cfgs = { level = "deny", check-cfg = ['cfg(kani)'] }

# cargo-shear does not follow the `#[path]` modules to the SDK file that uses `log`.
[package.metadata.cargo-shear]
ignored = ["log"]
```

- [x] **Step 4: Create `crates/sendspin-proofs/src/lib.rs`**

```rust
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
```

- [x] **Step 5: Create `crates/sendspin-proofs/verify.py`**

```python
"""Run the audio proofs and reject missing, partial or vacuous reports."""

import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import time

HERE = Path(__file__).resolve().parent
HARNESSES = {
    "duration_never_overflows": 2,
    "plan_never_exceeds_the_speed_limit": 3,
    "soft_limit_is_thirty_six_milliseconds": 1,
    "ramp_never_panics": 1,
}
MODULES = ("gain", "sync_correction", "types")
KANI = "0.69.0"
COMPILER = "beta-2026-12-22"


def code_only(source):
    """The proof source without comments, on one line."""
    return " ".join(re.sub(r"//[^\n]*", "", source).split())


def contract_digest(source):
    """Hash everything the proofs compile: harnesses, imports and module paths."""
    code = code_only(source)
    if code.count("#[kani::proof]") != len(HARNESSES):
        raise ValueError("Unexpected proof count")
    return hashlib.sha256(code.encode()).hexdigest()


def check_inputs():
    source = (HERE / "src" / "lib.rs").read_text()
    lock = json.loads((HERE / "spec.lock").read_text())
    if contract_digest(source) != lock["contract_asts"]["src/lib.rs"]:
        raise ValueError("Proof contract changed. Review before updating spec.lock")
    code = code_only(source)
    for module in MODULES:
        if f'#[path = "../../../src/audio/{module}.rs"] mod {module};' not in code:
            raise ValueError(f"Expected the SDK {module} module")
    if "#![forbid(unsafe_code)]" not in code or re.search(
        r"kani\s*::\s*(stub|stub_verified)\b", code
    ):
        raise ValueError("Unexpected proof stubs or unsafe policy")
    home = Path(os.environ.get("KANI_HOME", Path.home() / ".kani"))
    bundle = home / f"kani-{KANI}"
    toolchain = (bundle / "rust-toolchain-version").read_text().strip()
    if not toolchain.startswith(COMPILER + "-"):
        raise ValueError(f"Expected {COMPILER}, found {toolchain}")
    print("Verifier toolchain", toolchain, flush=True)


def check_report(report):
    """Kani's success status alone does not guarantee all covers were reached."""
    if f"Kani Rust Verifier {KANI} (cargo plugin)" not in report.splitlines():
        raise ValueError("Unexpected Kani version")
    runs = re.split(r"(?m)^Checking harness (\w+)\.\.\.\s*$", report)
    if sorted(runs[1::2]) != sorted(HARNESSES):
        raise ValueError("Missing, duplicate or unexpected harness")
    for name, result in zip(runs[1::2], runs[2::2], strict=True):
        count = HARNESSES[name]
        if (
            not re.search(r"\*\* 0 of [1-9]\d* failed\b", result)
            or f"** {count} of {count} cover properties satisfied" not in result
            or result.count("Status: SATISFIED") != count
            or "VERIFICATION:- SUCCESSFUL" not in result
        ):
            raise ValueError(f"Incomplete verification or unreachable cover in {name}")
    total = len(HARNESSES)
    if (
        f"Complete - {total} successfully verified harnesses, 0 failures, {total} total."
        not in report
    ):
        raise ValueError("Missing successful Kani summary")


def main():
    check_inputs()
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=HERE, text=True
    ).strip()
    print("SDK checkout", revision, flush=True)
    start = time.monotonic()
    run = subprocess.Popen(
        ["cargo", "kani", "--output-format", "regular"],
        cwd=HERE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    )
    try:
        report, _ = run.communicate(timeout=600)
    except subprocess.TimeoutExpired:
        # Solvers are grandchildren, so stop the whole group and show what it printed.
        os.killpg(run.pid, signal.SIGKILL)
        print(run.communicate()[0])
        raise
    try:
        if run.returncode:
            raise ValueError(f"cargo kani exited with {run.returncode}")
        check_report(report)
    except ValueError:
        print(report)
        raise
    for line in report.splitlines():
        if line.lstrip().startswith(
            (
                "Kani Rust",
                "CBMC ",
                "Checking harness",
                "** ",
                "VERIFICATION:",
                "Verification Time:",
                "Complete -",
            )
        ):
            print(line)
    print(f"Audio verification took {time.monotonic() - start:.2f}s")


if __name__ == "__main__":
    main()
```

- [x] **Step 6: Create `crates/sendspin-proofs/test_verify.py`**

```python
"""Offline checks for incomplete proof results."""

import unittest

from verify import check_report, contract_digest, HARNESSES, HERE


def successful_report():
    report = "Kani Rust Verifier 0.69.0 (cargo plugin)\n"
    for name, count in HARNESSES.items():
        report += f"Checking harness {name}...\n"
        report += " - Status: SATISFIED\n" * count
        report += "** 0 of 20 failed\n"
        report += f"** {count} of {count} cover properties satisfied\n"
        report += "VERIFICATION:- SUCCESSFUL\n"
    return report + "Complete - 4 successfully verified harnesses, 0 failures, 4 total."


class ProofReport(unittest.TestCase):
    def test_complete_run(self):
        check_report(successful_report())

    def test_partial_results_fail(self):
        full = successful_report()
        for invalid in (
            "",
            full.split("Complete -")[0],
            full.replace("duration_never_overflows", "soft_limit_is_thirty_six_milliseconds"),
            full.replace("Complete -", "Checking harness extra...\nComplete -"),
            full.replace("0 of 20 failed", "1 of 20 failed", 1),
            full.replace("3 of 3 cover", "2 of 3 cover"),
            full.replace("SATISFIED", "UNSATISFIABLE", 1),
            full.replace("SUCCESSFUL", "FAILED", 1),
        ):
            with self.subTest(report=invalid), self.assertRaises(ValueError):
                check_report(invalid)

    def test_weaker_contract_changes_the_digest(self):
        source = (HERE / "src" / "lib.rs").read_text()
        for strong, weak in (
            ("schedule.drop_every_n_frames > 200", "schedule.drop_every_n_frames > 0"),
            ("kani::assume(num_samples <= 1 << 43)", "kani::assume(num_samples <= 1 << 20)"),
        ):
            self.assertIn(strong, source)
            weakened = source.replace(strong, weak)
            self.assertNotEqual(contract_digest(source), contract_digest(weakened))

    def test_replacing_an_sdk_type_changes_the_digest(self):
        source = (HERE / "src" / "lib.rs").read_text()
        for real, fake in (
            ("use gain::GainRamp;", "struct GainRamp;"),
            ('#[path = "../../../src/audio/types.rs"]', '#[path = "types.rs"]'),
        ):
            self.assertIn(real, source)
            self.assertNotEqual(contract_digest(source), contract_digest(source.replace(real, fake)))

    def test_comments_do_not_change_the_digest(self):
        source = (HERE / "src" / "lib.rs").read_text()
        self.assertEqual(contract_digest(source), contract_digest(source + "// A note.\n"))
```

- [x] **Step 7: Create `crates/sendspin-proofs/spec.lock`**

```json
{
  "version": 1,
  "tla_files": {},
  "lean_files": {},
  "contract_asts": {
    "src/lib.rs": "c7b10983aa00eebd91eb38e613ca24612fc42327113b31bb334d393b1967910a"
  },
  "whitelisted_unsafe_files": []
}
```

- [x] **Step 8: Check that ordinary builds are unaffected**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features -- -D warnings`
Expected: no formatting output, and Clippy ends with `Finished` and no warning that names `sendspin-proofs`.

- [x] **Step 9: Run the runner's own tests**

Run: `python3 -B -m unittest discover -s crates/sendspin-proofs`
Expected: `Ran 5 tests` and `OK`. A digest mismatch here means `src/lib.rs` was not typed exactly as written.

- [x] **Step 10: Run the proofs and see them pass**

Run: `RUSTUP_TOOLCHAIN=1.98.0 python3 -B crates/sendspin-proofs/verify.py`
Expected: four `VERIFICATION:- SUCCESSFUL` lines, then `Complete - 4 successfully verified harnesses, 0 failures, 4 total.` The measured run took 24 seconds on a warm build. The first build takes a few minutes longer.

- [x] **Step 11: Stage the files**

```bash
git add Cargo.toml crates/sendspin-proofs
```

- [x] **Step 12: Plant each fault and see the proof fail**

The command for each row is the one below with the harness name filled in.

```bash
cargo +1.98.0 kani -p sendspin-proofs --output-format regular --exact --harness <harness>
```

| Change | Harness | Expected |
| --- | --- | --- |
| `src/audio/sync_correction.rs:60`: replace `max_speed_correction: 0.0045,` with `max_speed_correction: 0.0055,` | `plan_never_exceeds_the_speed_limit` | `VERIFICATION:- FAILED` on the two 200-frame assertions |
| The same change | `soft_limit_is_thirty_six_milliseconds` | `VERIFICATION:- FAILED` on `limit == 36_000` |
| `src/audio/types.rs:51`: replace `* 1_000_000 +` with `* 2_000_000 +` | `duration_never_overflows` | `VERIFICATION:- FAILED` with `attempt to multiply with overflow` |
| `src/audio/gain.rs:161-162`: delete the line `.min(self.ramp_frames_remaining);` and end the line above it with `;` | `ramp_never_panics` | `VERIFICATION:- FAILED` with `attempt to subtract with overflow` |

Restore after each change.

```bash
git restore src/audio/sync_correction.rs src/audio/types.rs src/audio/gain.rs && git diff --stat
```

Expected after the last restore: `git diff --stat` prints nothing.

- [x] **Step 13: Commit**

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "test(audio): prove overflow, speed limit and reanchor bounds with opt-in Kani"
```

---

### Task 8: Proof documentation and the opt-in CI job

**Files:**
- Create: `crates/sendspin-proofs/README.md`
- Create: `.github/workflows/kani.yml`

**Interfaces:**
- Consumes: the four harness names, the seven witnesses and the runner from Task 7.
- Produces: nothing later tasks call.

- [x] **Step 1: Create `crates/sendspin-proofs/README.md`**

```markdown
# Sendspin proofs

This crate holds opt-in Kani proofs. They check arithmetic in the audio path
for every input in a stated range, where ordinary tests can only sample. The
[proofs](src/lib.rs) compile three SDK files by path:
[gain.rs](../../src/audio/gain.rs),
[sync_correction.rs](../../src/audio/sync_correction.rs) and
[types.rs](../../src/audio/types.rs). In an ordinary build the crate is empty,
so ordinary SDK builds and tests need no verifier.

## Run from the SDK checkout

Use rustup and a [supported Kani host](https://model-checking.github.io/kani/install-guide.html).
The suite uses Rust 1.98.0 for installation, Kani 0.69.0 and its bundled
CBMC 6.11.0. Kani setup installs the matching beta-2026-12-22 compiler.

~~~sh
rustup toolchain install 1.98.0 --profile minimal
cargo +1.98.0 install --locked kani-verifier --version 0.69.0
cargo +1.98.0 kani setup
python3 -B -m unittest discover -s crates/sendspin-proofs
python3 -B crates/sendspin-proofs/verify.py
~~~

The runner requires Python 3.11+, the pinned verifier, exactly four successful
harnesses and all seven reachability witnesses. A nonzero exit, a 600-second
timeout, an incomplete report or a missing witness fails the run. The
[Kani proofs job](../../.github/workflows/kani.yml) has a 15-minute total
budget including installation. Use manual dispatch, or check the **Run Kani
proofs** box in a pull request description. Use `- [x] Run Kani proofs` as the
complete line. The job skips pull requests from other repositories.

To inspect one result or obtain a concrete input on failure, run the following
from the checkout. Substitute the harness name from the table as needed.

~~~sh
cargo kani -p sendspin-proofs --exact --harness duration_never_overflows -Z concrete-playback --concrete-playback print
~~~

## Scope and evidence

| Harness | Requirement | Bounds |
| --- | --- | --- |
| `duration_never_overflows` | Converting a sample count to microseconds never overflows and never goes negative. | Up to 2^43 samples, any nonzero channel count and sample rate |
| `plan_never_exceeds_the_speed_limit` | A plan never inserts and drops at once, corrects in the direction of the error, never corrects while it reanchors and leaves more than 200 frames between corrections. | Every signed 64-bit error, every 32-bit sample rate, both hysteresis states |
| `soft_limit_is_thirty_six_milliseconds` | The error from which the player reanchors is exactly 36,000 microseconds. | No inputs |
| `ramp_never_panics` | Two successive `GainRamp::advance` calls complete without overflow. | Every sample rate, starting gain and frame count, with both targets from 0.0 to 1.0 |

The proofs make three assumptions, each a limit of capacity or of a trusted
caller. A buffer holds at most 2^43 samples, which is 32 TiB. The channel
count and sample rate are nonzero: `StreamDecoder::new` rejects zero for both,
and `duration_us` itself asserts it in debug builds. `AudioFormat` is a public
struct, so a caller that builds one by hand with a zero is outside the proof.
Target gains lie from 0.0 to 1.0, because `GainControl::gain` ends in a clamp
to that range. The proofs use no stubs.

These checks do not prove that a duration is rounded correctly, that a
correction interval has the right value below the limit, or anything about
`plan_within` with a time budget other than the default eight seconds. The
ordinary tests in `tests/audio_format.rs`, `tests/sync_correction.rs` and
`src/audio/sync_correction/guards.rs` cover those with exact values. Above
2^43 samples `duration_us` does overflow. The gain a ramp applies to audio is
outside the proof, as is everything that needs a clock, a thread or a socket.

## Reproduce the faults

In a disposable worktree, make one change at a time and run the focused proof.
Each must fail.

| Change | Harness | Failure |
| --- | --- | --- |
| In `sync_correction.rs`, set `max_speed_correction` to `0.0055` | `plan_never_exceeds_the_speed_limit` | The 200-frame assertions |
| The same change | `soft_limit_is_thirty_six_milliseconds` | `limit == 36_000` |
| In `types.rs`, multiply frames by `2_000_000` | `duration_never_overflows` | Multiplication overflow |
| In `gain.rs`, remove `.min(self.ramp_frames_remaining)` from `advance` | `ramp_never_panics` | Subtraction overflow |

## Audit

Initial evidence uses SDK `d9207fe` on Linux x86-64. All four harnesses passed
with seven of seven witnesses in 21.52 seconds on a warm build, excluding
setup. Record the exact checkout, versions, runtime and any scope changes on
subsequent runs.

1. **Specification. PASS.** The four changes above each failed their intended
   check and the unchanged SDK passed.
2. **Implementation. PASS.** The checker compiles the SDK's own source files.
   Under Kani the crate adds the `log` crate because `gain.rs` logs.
3. **Bounds. BOUNDED.** The table defines each input domain. The planner
   proof uses the Kissat solver. An exact check of duration rounding over
   64-bit inputs did not finish in 600 seconds and is left to ordinary tests.
4. **Trusted components. DOCUMENTED.** Trust the Kani compiler, CBMC, Kissat
   and their model of floating-point arithmetic, plus the three assumptions
   above. The proof crate forbids unsafe code.

Maintenance is this crate, a small report checker and one optional CI
job. Changes to an SDK module location, the Kani version or the report format
require review. The `spec.lock` digest covers all of `src/lib.rs` apart from
comments: the proof functions with their assumptions, the imports and the
module paths. Review the assertions, bounds and witnesses before updating the
digest with `contract_digest` in
[verify.py](verify.py). Rerun the faults when a contract changes.
```

Write the two `~~~` blocks above as ordinary triple-backtick fences in the file. They are shown with tildes here only so they nest inside this plan.

- [x] **Step 2: Create `.github/workflows/kani.yml`**

```yaml
name: Kani proofs

on:
  workflow_dispatch:
  pull_request:
    types: [opened, reopened, synchronize, edited]

permissions:
  contents: read

concurrency:
  group: kani-${{ github.event.pull_request.number || github.ref }}
  cancel-in-progress: true

jobs:
  proofs:
    if: >-
      github.event_name == 'workflow_dispatch' ||
      (github.event.pull_request.head.repo.full_name == github.repository &&
       contains(github.event.pull_request.body, '[x] Run Kani proofs'))
    runs-on: ubuntu-24.04
    timeout-minutes: 15
    env:
      RUSTUP_TOOLCHAIN: 1.98.0
      CARGO_TERM_COLOR: never
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          ref: ${{ github.event.pull_request.head.sha || github.sha }}
          persist-credentials: false
      - name: Install the pinned verifier and its Rust compiler
        run: |
          rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal
          cargo install --locked kani-verifier --version 0.69.0
          cargo kani setup
          cargo kani --version
      - name: Check the runner and run the proofs
        run: |
          python3 -B -m unittest discover -s crates/sendspin-proofs
          python3 -B crates/sendspin-proofs/verify.py
```

- [x] **Step 3: Check both files**

Run: `typos crates/sendspin-proofs .github/workflows/kani.yml && actionlint .github/workflows/kani.yml && echo checked`
Expected: `checked` and nothing else.

- [x] **Step 4: Commit**

```bash
git add crates/sendspin-proofs/README.md .github/workflows/kani.yml
```

```bash
git -c user.name="$(git log -1 --format=%an d9207fe)" -c user.email="$(git log -1 --format=%ae d9207fe)" commit -m "ci: add the opt-in Kani proofs job and its scope notes"
```

---

### Task 9: Verify the whole set and push

**Files:**
- None changed.

**Interfaces:**
- Consumes: every guard from Tasks 1 to 7.
- Produces: the evidence that step 1 is done.

- [x] **Step 1: The repository's own formatting and Clippy gates**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features -- -D warnings`
Expected: no formatting output, and Clippy ends with `Finished`.

- [x] **Step 2: Whole test suite**

Run: `cargo test --workspace --all-features 2>&1 | rg "^test result" | awk '{p+=$4; f+=$6; i+=$8} END {print p, "passed", f, "failed", i, "ignored"}'`
Expected: `587 passed 0 failed 2 ignored`

- [x] **Step 3: Re-run the mutants the old tests missed**

```bash
cargo mutants --output target/guards -j 3 --all-features \
  --re '^src/audio/gain.rs:163:20:' \
  --re '^src/audio/sync_correction.rs:125:35:' --re '^src/audio/sync_correction.rs:126:57:' \
  --re '^src/audio/sync_correction.rs:127:46:' --re '^src/audio/sync_correction.rs:127:30:' \
  --re '^src/audio/sync_correction.rs:146:21:' \
  --re '^src/audio/types.rs:51:36:' --re '^src/audio/types.rs:51:43:' \
  --re '^src/sync/clock.rs:278:9:' \
  --re '^src/sync/raw_clock.rs:46:28:' --re '^src/sync/raw_clock.rs:67:32:' \
  --re '^src/sync/raw_clock.rs:70:13:' --re '^src/sync/raw_clock.rs:72:20:' \
  --re '^src/audio/decode/opus.rs:104:52:' --re '^src/audio/decode/opus.rs:104:41:' \
  --re '^src/audio/decode/pcm.rs:125:64:' --re '^src/audio/decode/pcm.rs:125:37:' \
  --re '^src/audio/decode/pcm.rs:128:17:' --re '^src/audio/decode/pcm.rs:138:72:' \
  --re '^src/audio/decode/pcm.rs:138:45:' --re '^src/audio/decode/pcm.rs:141:17:'
cat target/guards/mutants.out/missed.txt
```

Expected: `45 mutants tested`, about ten minutes. Every line of `missed.txt` must be one of these nine, which cannot change behaviour.

```text
src/audio/gain.rs:163:20: replace > with >= in GainRamp::advance
src/audio/sync_correction.rs:126:57: replace > with >= in CorrectionPlanner::plan_within
src/audio/sync_correction.rs:146:21: replace > with >= in CorrectionPlanner::plan_within
src/audio/decode/pcm.rs:125:64: replace | with ^ in <impl Conversion for i32>::from_i24_le
src/audio/decode/pcm.rs:125:37: replace | with ^ in <impl Conversion for i32>::from_i24_le
src/audio/decode/pcm.rs:128:17: replace | with ^ in <impl Conversion for i32>::from_i24_le
src/audio/decode/pcm.rs:138:72: replace | with ^ in <impl Conversion for i32>::from_i24_be
src/audio/decode/pcm.rs:138:45: replace | with ^ in <impl Conversion for i32>::from_i24_be
src/audio/decode/pcm.rs:141:17: replace | with ^ in <impl Conversion for i32>::from_i24_be
```

The measured run reported 36 caught, 8 missed and 1 that did not compile. One of the nine was reported as caught because `test_stalled_handshake_is_reaped_and_frees_slot`, an existing timing test, failed on a busy machine. Any other mutant in `missed.txt` is a gap. Stop and report it.

When this plan was executed the run reported 34 caught, 10 missed and 1 that did not compile. The ten were the nine above and `src/audio/synced_player.rs:1194:13`, a callback counter used only in log lines. The tool's filter sweeps in three such `delete field` mutants that are not conversions. That one was caught in the earlier run and missed in this one, so the existing test that catches it depends on timing. It is recorded in the design doc under "Found along the way".

- [x] **Step 4: Proofs**

Run: `python3 -B -m unittest discover -s crates/sendspin-proofs && RUSTUP_TOOLCHAIN=1.98.0 python3 -B crates/sendspin-proofs/verify.py`
Expected: `OK`, then `Complete - 4 successfully verified harnesses, 0 failures, 4 total.`

- [x] **Step 5: Confirm shipped code is untouched**

Run: `git diff --stat d9207fe -- src ':!src/audio/sync_correction/guards.rs' ':!src/audio/decode/pcm/guards.rs'`
Expected: exactly two files, `src/audio/decode/pcm.rs` with 3 insertions and `src/audio/sync_correction.rs` with 5, and no deletions.

- [x] **Step 6: Confirm the published package is unchanged**

Run: `cargo package --list --allow-dirty | rg "^crates" | wc -l`
Expected: `0`. The proof crate is not shipped inside the library.

- [x] **Step 7: Push the branch**

```bash
git push -u origin phillip/wonderful-lovelace-5dsotd
```

Expected: the branch is updated. The owner then asked for a pull request to the fork.


---

### Task 10: Whole-branch review and its fixes

**Files:**
- Modify: `tests/opus_decoder.rs`, `tests/raw_clock.rs`, `tests/audio_format.rs`, `src/audio/sync_correction/guards.rs`
- Modify: `crates/sendspin-proofs/src/lib.rs`, `verify.py`, `test_verify.py`, `spec.lock`, `README.md`
- Modify: `.github/workflows/kani.yml`
- Modify: `docs/superpowers/specs/2026-12-25-lint-guards-design.md`

**Interfaces:**
- Consumes: the finished branch from Task 9.
- Produces: the branch the pull request is opened from.

The Native approach ends with one independent review of the whole branch. The code in Tasks 1 to 8 above is shown as it stands after that review, so this task lists what the review changed.

- [x] **Step 1: Run the review**

A fresh reviewer read `git diff d9207fe HEAD` without being told the expected result, and planted its own faults in a scratch worktree.

- [x] **Step 2: Pin two rewrites the guards let through**

| Fault | Guard added | Seen to fail |
| --- | --- | --- |
| `opus.rs:104`: `.round() as i64 as i32`, which turns a full-scale sample into the most negative value | `full_scale_samples_saturate_at_the_integer_limits` in `tests/opus_decoder.rs` | Yes |
| `sync_correction.rs:126`: `if excess_us > 0 && !remaining.is_zero()`, which drops the deadline when no time is left | `speed_limit_sets_the_rate_when_no_time_is_left` in `src/audio/sync_correction/guards.rs` | Yes |

- [x] **Step 3: Make the proof runner reject a replaced SDK type**

The digest in `spec.lock` covered only the proof functions, so replacing `use gain::GainRamp;` with a local stub still passed. It now covers all of `src/lib.rs` bar comments, and `test_verify.py` has a case for it. The ramp proof's witness names inputs that start a ramp. A timed-out run prints its output and stops its solvers.

- [x] **Step 4: Smaller fixes**

- `tests/raw_clock.rs`: the lower bound of the forward test no longer fails if the thread stalls for two seconds.
- `tests/audio_format.rs`: the sweep up to 2^40 frames is compiled only where `usize` is 64 bits.
- `.github/workflows/kani.yml`: a newer run cancels an older one for the same pull request.
- `crates/sendspin-proofs/README.md`: the zero-rate assumption is worded as what it is, and the note on pull requests from other repositories is added.

- [x] **Step 5: Correct the inventory**

The review showed the design's count of risky lines had missed `audio/synced_player.rs`, `audio/diagnostics.rs` and `opus.rs:36`. A mutation run over the queue arithmetic there found it already guarded. Nine timing lines inside the audio callback are not guarded and cannot be without moving code. The design doc records them under Accepted gaps, with the rule that step 2 moves that arithmetic into plain functions and tests them before rewriting those lines.

- [x] **Step 6: Verify again**

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features 2>&1 | rg "^test result" | awk '{p+=$4; f+=$6; i+=$8} END {print p, "passed", f, "failed", i, "ignored"}'
python3 -B -m unittest discover -s crates/sendspin-proofs && RUSTUP_TOOLCHAIN=1.98.0 python3 -B crates/sendspin-proofs/verify.py
```

Expected: Clippy ends with `Finished`, then `587 passed 0 failed 2 ignored`, then `OK` and `Complete - 4 successfully verified harnesses, 0 failures, 4 total.`

- [x] **Step 7: Fix what CI showed**

The first version of the full-scale test used a tone at exactly full scale and relied on the codec overshooting it. That held on the development machine and not on the Linux runner, where no decoded sample reached 1.0. The test now drives the encoder at twice full scale, which the codec clips to exactly full scale for most of each cycle, and it requires more than 100 clipped samples of each sign.

- [x] **Step 8: Commit and push**

The fixes are three commits: the two tests with the hardened bounds, the proof runner, and the documents.
