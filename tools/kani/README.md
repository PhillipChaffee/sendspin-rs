# Kani proofs

[src/audio/proofs.rs](../../src/audio/proofs.rs) holds Kani proofs of arithmetic
in the audio path. A proof checks every input in a stated range, where an
ordinary test can only sample. The module is compiled only under `cargo kani`,
so ordinary builds and tests need no verifier.

## Run

Use rustup and a [supported Kani host](https://model-checking.github.io/kani/install-guide.html).
Kani compiles the whole crate, so the host also needs what an ordinary build
needs: on Linux, the ALSA development headers (`libasound2-dev`).
The [Kani proofs job](../../.github/workflows/kani.yml) runs the same commands
on every pull request.

```sh
rustup toolchain install 1.98.0 --profile minimal
cargo +1.98.0 install --locked kani-verifier --version 0.69.0
cargo +1.98.0 kani setup
python3 -B -m unittest discover -s tools/kani
python3 -B tools/kani/verify.py
```

`cargo kani` succeeds even when a `kani::cover!` is never reached, which would
leave a proof that checks nothing. [verify.py](verify.py) runs `cargo kani` and
also requires each harness it lists, with every one of its covers reached. A
new harness or cover is added to that list. It needs Python 3.11 or later.

To see one result, or a concrete input when a proof fails:

```sh
cargo kani --exact --harness audio::proofs::duration_never_overflows -Z concrete-playback --concrete-playback print
```

## What is proved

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
to that range. The proofs use no stubs, and they trust the Kani compiler, CBMC,
Kissat and their model of floating-point arithmetic.

## What is not proved

The proofs do not show that a duration is rounded correctly, that a correction
interval has the right value below the limit, or anything about `plan_within`
with a time budget other than the default eight seconds. The tests in
`tests/audio_format.rs`, `tests/sync_correction.rs` and
`src/audio/sync_correction/tests.rs` cover those with exact values. An exact
check of duration rounding over 64-bit inputs did not finish in 600 seconds.
Above 2^43 samples `duration_us` does overflow. The gain a ramp applies to
audio is outside the proofs, as is everything that needs a clock, a thread or
a socket.

## Check that a proof can fail

Make one change at a time and run the focused proof. Each must fail. Do this
again when a harness changes.

| Change | Harness | Failure |
| --- | --- | --- |
| In `sync_correction.rs`, set `max_speed_correction` to `0.0055` | `plan_never_exceeds_the_speed_limit` | The 200-frame assertions |
| The same change | `soft_limit_is_thirty_six_milliseconds` | `limit == 36_000` |
| In `types.rs`, multiply frames by `2_000_000` | `duration_never_overflows` | Multiplication overflow |
| In `gain.rs`, remove `.min(self.ramp_frames_remaining)` from `advance` | `ramp_never_panics` | Subtraction overflow |
