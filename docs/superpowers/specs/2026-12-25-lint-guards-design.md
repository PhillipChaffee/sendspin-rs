# Lint guards design

Date 2026-12-25. Fork commit `d9207fe`. Status built, and corrected after a review of the finished branch.

## Why

The fork will adopt the full-lint rules next. The whole-tree check reports
2,377 blocking findings, and clearing them means editing most files by hand.
Most of those edits cannot change behaviour (documentation, visibility,
formatting). A small number sit on lines where a careless edit changes what a
speaker plays. This step puts a guard on each of those lines first, so the
lint work that follows fails loudly if it changes behaviour.

This is step 1 of 3. Step 2 is the lint work. Step 3 is wider verification,
including Loom for the concurrent code.

## The risky spots

Shipped code has 74 of them. Test code has none that matter here.

The first version of this table listed 26 conversions in seven files and
missed three places: `audio/synced_player.rs`, `audio/diagnostics.rs` and
`opus.rs:36`. An independent review of the finished branch found them. The
table is now the measured one, and "What the review added" below says what
was done about the extra lines.

| Kind | Count | Where |
| --- | --- | --- |
| Number conversions the lints flag | 62 lines | 27 in `audio/decode/opus.rs`, `audio/decode/pcm.rs`, `audio/gain.rs`, `audio/sync_correction.rs`, `audio/types.rs`, `sync/clock.rs` and `sync/raw_clock.rs`. 33 in `audio/synced_player.rs`. 2 in `audio/diagnostics.rs` |
| `expect` calls | 10 | `protocol/client_builder.rs`, `protocol/listener.rs`, `protocol/manager.rs`, `protocol/noise.rs`, `roles.rs` |
| `unsafe` blocks | 2 | `sync/raw_clock.rs` |

## What the existing tests already catch

Measured, not assumed. Three checks ran against the existing test suite,
over the 38 spots of the first inventory.

| Check | Result |
| --- | --- |
| Line coverage of the 38 lines | 35 run. Not run are `manager.rs:462`, `raw_clock.rs:68` and `raw_clock.rs:134` |
| cargo-mutants on and around the lines, 177 mutants | 146 caught, 23 missed, 8 did not compile |
| Six rounding faults planted by hand, since cargo-mutants does not change casts | 2 caught, 4 missed |

Of the 23 missed mutants, 14 are real gaps and 9 cannot change behaviour
(listed under Accepted gaps). The clock filter in `sync/clock.rs` needs
nothing new. All of its mutants and both of its rounding faults were caught,
bar one in the wrapper around it.

## What the review added

The 35 conversion lines the first inventory missed, measured afterwards.

| Lines | What they compute | State |
| --- | --- | --- |
| `synced_player.rs` 204, 206, 323, 375, 376 | Where in the queue playback resumes and how the cursor advances | Guarded already. Existing tests catch all 20 mutants on these lines |
| `synced_player.rs` 1761, 1860, 1864, 1925, 1953, 1956, 1976, 1980, 2130 | Timing inside the audio callback: the output delay, the start offset, the sync error and the handoff to the next stream | Not guarded. See Accepted gaps |
| `synced_player.rs` 410, 425, 1763, 1929, 2005 to 2097, 2274 and `diagnostics.rs` 178, 188 (19 lines) | Numbers printed in log lines | Not guarded. They cannot change what plays |
| `synced_player.rs` 1472 | The channel count handed to the audio device, widened without loss | Not guarded. The safe rewrite is checked by the compiler |
| `synced_player.rs` 1624 | The static delay getter | Not guarded. The stored value is clamped to 5,000 ms, so the conversion cannot truncate |
| `opus.rs:36` | The sample rate handed to the Opus decoder | Runs in existing tests. It wraps only above 2^31 Hz |

The same review found two rewrites the guards let through, a wrapping
conversion of a full-scale Opus sample and a zero time budget in
`plan_within`. Each now has a test that was seen to fail on the fault. It
also showed that the proof runner accepted a run against a replaced SDK type.
The `spec.lock` digest now covers the whole proof source bar comments.

## Goals

1. Every real gap above is closed by a test or proof that was seen to fail
   when the fault is planted.
2. Properties that must hold for every input, and that a test can only
   sample, are proved with Kani where Kani finishes.
3. Anything left unguarded is written down with the reason.

## Not goals

- Fixing a lint finding or a defect. Both belong to later steps.
- Raising coverage toward the 95% target. That is part of step 2.
- Loom, Miri and Proptest. Step 3.
- Changing how shipped code behaves or what the library depends on.

## Decisions

### One guard per gap, picked by what the measurements showed

| Code | Gap | Guard |
| --- | --- | --- |
| `CorrectionPlanner::plan` | Interval rounding, the speed cap value and the exact reanchor threshold are untested | Exact-value tests in `tests/sync_correction.rs` |
| `plan_within`, `max_soft_correction_us`, `SyncErrorFilter` | The deadline term, a zero time budget, truncation of the soft cap and rounding of recorded corrections are untested. All three are crate-private | Exact-value tests in `src/audio/sync_correction/guards.rs` |
| `Clock::micros_to_instant`, `Clock::instant_to_micros`, `ClockSync::server_to_local_instant` | Direction and size of the bridge are untested, and one branch never runs | Tests in `tests/raw_clock.rs` that bracket each result between two `Instant` readings |
| `AudioFormat::duration_us` | The round-to-nearest term is untested | A sweep against wide integer arithmetic in `tests/audio_format.rs` |
| `OpusDecoder::decode` | Scale, sign, rounding and clipping of the float to integer step are untested. The only test decodes silence | A sample-by-sample comparison with an independent conversion in `tests/opus_decoder.rs`, for a quiet tone and for a full-scale one that clips |
| 24-bit sample conversion | No gap in the mutants, but the lint fix will rewrite the sign extension | A test over all 16,777,216 values in `src/audio/decode/pcm/guards.rs` |
| Overflow in `duration_us`, the speed limit of `plan`, the reanchor threshold, the gain ramp | Tests can only sample these | Four Kani proofs in `crates/sendspin-proofs/` |

Randomised tests turned out to be unnecessary for this step. Where the input
space is small enough the tests cover all of it, and where it is not Kani
covers it.

### Kani where it finishes, tests where it does not

Trials on this machine with Kani 0.69.0.

| Proof | Result |
| --- | --- |
| No overflow in `duration_us` up to 2^43 samples | Proved in 0.1 s |
| The planner never exceeds the speed limit, for every error and sample rate | Proved in 16 s |
| The reanchor threshold is exactly 36,000 microseconds | Proved in 0.04 s |
| The gain ramp never overflows | Proved in 0.7 s |
| `duration_us` rounds correctly for every 64-bit input | Did not finish in 600 s, with two solvers and three smaller bounds |
| The gain applied to audio stays between 0 and 1 | Did not finish in 600 s once the per-sample loop was included |

The two that did not finish are covered by ordinary tests with exact values.

### Where the tests live

Tests go in their own files. Tests of public behaviour go in `tests/`. Tests
of crate-private functions go in `src/<module>/guards.rs`, pulled in by a
test-only `mod guards;` in the module. Those hooks, in `sync_correction.rs`
and `pcm.rs`, are the only edits to shipped files.

### Where the proofs live

In `crates/sendspin-proofs/`, an ordinary crate in the repository's Cargo
workspace. The root package becomes the workspace root and stays the default
member, so plain `cargo build` and `cargo test` behave as before. In an
ordinary build the proof crate is empty. Under Kani it compiles three
production files by path, because the proofs need functions the library does
not export. It has a runner that rejects partial or vacuous results, a
`spec.lock` digest of the proof contracts, and an opt-in CI job.

Three things follow from making it a workspace member, each checked in a
scratch copy.

- `cargo fmt` now reads the library files a second time through the proof
  crate, so the hook in `sync_correction.rs` names its file with `#[path]`.
- The crate's one dependency, `log`, is declared for Kani builds only, so an
  ordinary build has no unused dependency.
- `cargo package` leaves the crate out of the published library.

One cost is accepted. A project that is itself a workspace and keeps this
repository inside its own tree as a path dependency now gets Cargo's
`multiple workspace roots` error, and has to add the path to its workspace's
`exclude` list. Depending on the library from a registry, from git or from a
path outside the consumer's tree is unaffected. The fork is going to hold the
library and a command-line program in one workspace, so the root was going to
become a workspace anyway.

### The fork-only folder is gone

`.github/fork/` and its workflow held a check that ran full-lint from outside
the crate, so the fork could stay close to upstream. That is no longer the
aim. Both were removed in the commit `ci: remove the fork-only quality check`.
Step 2 adopts full-lint directly. The
clock burst proofs in the open pull request for issue 21 still target that
folder, and should move into `crates/sendspin-proofs/` when that work lands.

### Every guard must be seen to fail

A test that pins existing behaviour passes the first time it runs, so "write
a failing test first" does not apply. Instead each task plants a named fault
in a scratch edit, sees the new guard fail, and restores the file. A guard
that cannot be made to fail is not committed.

## Accepted gaps

| Spot | Why it stays unguarded |
| --- | --- |
| Nine timing lines in the audio callback, `synced_player.rs` 1761 to 2130 | The callback is a closure built with the audio device, and no test can run it without one. Three planted sign flips there pass the whole suite. A guard needs the arithmetic moved into plain functions first, which is an edit to shipped code. **Step 2 must do that move and add tests for the new functions before it rewrites these lines.** Until then they are the one place where a lint fix could change what plays without a test failing |
| 19 log-only conversions, the channel count at `synced_player.rs:1472` and the static delay getter at 1624 | See "What the review added" |
| `manager.rs:462` | Runs only when a server disconnects in the same instant another finishes its handshake. A test cannot force that ordering. The lint fix there is three lines and gets reviewed by eye |
| `raw_clock.rs:134` and both `unsafe` blocks | The fallback runs only if the kernel rejects the raw monotonic clock. The full-lint rules forbid `unsafe`, so step 2 decides whether these blocks survive at all. Miri waits for that decision |
| The other nine `expect` calls | Their success paths already run in existing tests. Their failure paths are states the surrounding code rules out |
| Nine mutants | They cannot change behaviour. Six swap `\|` for `^` on bytes that share no bits. Two change `>` to `>=` where the value is never zero. One differs only for a gain that is not a number, which debug builds reject first |
| Rounding of the Opus sample below one part in 2^31 across platforms | Guarded on the machine that runs the tests. The reference conversion is recomputed there, so the test does not depend on a stored value |

## Found along the way

These are not fixed here. Each wants its own issue.

1. **Clock arithmetic overflows on hostile timestamps.** `max_error` and
   `ClockSync::update` subtract the server's timestamps unchecked, and
   `client.rs:932` passes `server/time` fields straight in. Kani finds the
   overflow in under a second. A debug build panics and a release build wraps
   to a wrong value. Within a century of microseconds the result is correct
   (also proved).
2. **`duration_us` overflows above 2^43 samples.** Not reachable. That
   buffer would be 32 TiB.
3. **One existing test is timing-sensitive.**
   `test_stalled_handshake_is_reaped_and_frees_slot` failed once while the
   machine was busy with the mutation run.
4. **The lifetime callback count is not reliably tested.** Deleting the
   field that `CallbackStats::reset_for_playback_reset` keeps
   (`synced_player.rs:1194`) was caught in one mutation run and missed in the
   next. The count is used only in log lines.

## Open decisions

Defaults are chosen. Say so if any should change.

1. In-crate guard tests use `src/<module>/guards.rs` behind a test-only hook.
   The alternative keeps shipped files untouched but hides those tests from
   coverage and mutation testing.
2. One proof crate, `sendspin-proofs`, for all Kani proofs, not one crate
   per topic.
3. Commits are authored in the repository owner's name with no agent
   attribution.

## Left to the builder

The exact test code, proof code, runner and fault list are in the plan at
`docs/superpowers/plans/2026-12-25-lint-guards.md`. Everything in it was run
in a scratch copy of `d9207fe` before the plan was written.
