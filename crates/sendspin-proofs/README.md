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

```sh
rustup toolchain install 1.98.0 --profile minimal
cargo +1.98.0 install --locked kani-verifier --version 0.69.0
cargo +1.98.0 kani setup
python3 -B -m unittest discover -s crates/sendspin-proofs
python3 -B crates/sendspin-proofs/verify.py
```

The runner requires Python 3.11+, the pinned verifier, exactly four successful
harnesses and all seven reachability witnesses. A nonzero exit, a 600-second
timeout, an incomplete report or a missing witness fails the run. The
[Kani proofs job](../../.github/workflows/kani.yml) has a 15-minute total
budget including installation. Use manual dispatch, or check the **Run Kani
proofs** box in a pull request description. Use `- [x] Run Kani proofs` as the
complete line. The job skips pull requests from other repositories.

To inspect one result or obtain a concrete input on failure, run the following
from the checkout. Substitute the harness name from the table as needed.

```sh
cargo kani -p sendspin-proofs --exact --harness duration_never_overflows -Z concrete-playback --concrete-playback print
```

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
