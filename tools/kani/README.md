# Kani proofs

A test tries the inputs someone picked. A [Kani](https://model-checking.github.io/kani/) proof
tries every input in a range. Each `proofs.rs` sits next to the code it calls, and only
`cargo kani` compiles it.

## Run

```sh
cargo install --locked kani-verifier --version 0.69.0
cargo kani setup
tools/kani/verify.sh
```

This takes about two minutes and needs `jq`, and on Linux the ALSA headers (`libasound2-dev`).
`cargo kani` alone also passes a proof that never reaches its assertions, so
[verify.sh](verify.sh) reads its results and refuses one. It cannot tell that an assertion was
deleted or says too little: review a `proofs.rs` as closely as the code it covers.

To see the input that breaks a proof:

```sh
cargo kani --harness duration_never_overflows -Z concrete-playback --concrete-playback print
```

## What is proved

| Proof | What holds | For |
| --- | --- | --- |
| `duration_never_overflows` | A buffer's duration never overflows or goes negative. | Up to 2^43 samples, any channel count and rate but zero |
| `duration_is_the_nearest_microsecond` | The duration is rounded to the nearest microsecond. | Mono and stereo, up to 2^42 frames and 384 kHz |
| `plan_corrects_within_the_speed_limit` | The planner reanchors from 36 ms, leaves small errors alone, and in between corrects in the right direction, at most once in 222 frames. | Every error, sample rate and time budget up to 8 seconds |
| `a_new_plan_keeps_the_spacing` | Planning again never brings two corrections closer than 222 frames. | Every interval the planner gives |
| `advance_moves_to_the_target` | The gain stays from 0.0 to 1.0 and moves only toward its target. | Two calls, at every rate and frame count |
| `twenty_four_bit_samples_keep_their_level` | A 24-bit device gets the sample's level, within one step and never wrapped. | Every `f32`, infinities and NaN included |
| `conversions_keep_every_microsecond` | A new filter changes no time. After one sample, the offset converts to zero and back. | Times and offsets up to 2^53 us, or 285 years |
| `the_second_sample_sets_the_offset` | Client time converts to server time exactly, in the first state the player uses. | Times and offsets up to 2^52 us |
| `to_server_time_is_the_nearest_microsecond` | With a fractional offset and no drift, it converts to the nearest microsecond. | Times and offsets up to 2^52 us |

Left to ordinary tests: how long a correction takes, `GainRamp::apply`, clock drift, server time to
client time past the cases above, and the audio callback (`tests/player_callback`).
