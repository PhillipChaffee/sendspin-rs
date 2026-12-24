# Clock burst verification

This opt-in suite for #21 checks the synchronous part of #2 against the
[RC2 clock rules](https://github.com/Sendspin/spec/blob/1.0.0-rc2/messaging.md#clock-synchronization).
The [proof crate](proofs.rs) compiles the SDK's [burst implementation](../../../src/protocol/clock_burst.rs)
by path. The async [client](../../../src/protocol/client.rs) calls that same
`Burst::observe` function. Ordinary SDK builds and tests need no verifier.

## Run from the SDK checkout

Use rustup and a [supported Kani host](https://model-checking.github.io/kani/install-guide.html).
The pilot uses Rust 1.98.0 for installation, Kani 0.69.0 and its bundled
CBMC 6.11.0. Kani setup installs the matching beta-2026-12-22 compiler.

```sh
rustup toolchain install 1.98.0 --profile minimal
cargo +1.98.0 install --locked kani-verifier --version 0.69.0
cargo +1.98.0 kani setup
python3 -B -m unittest discover -s .github/fork/kani
python3 -B .github/fork/kani/verify.py
```

The runner requires Python 3.11+, the pinned verifier, exactly three successful
harnesses and all seven reachability witnesses. A nonzero exit, a 300-second
timeout, an incomplete report or a missing witness fails the run. The
[fork job](../../workflows/kani-clock.yml) has a 15-minute total budget
including installation. Use manual dispatch once the workflow is on main, or
check the **Run Kani clock proofs** box in a same-fork PR description. Use
`- [x] Run Kani clock proofs` as the complete line.

To inspect one result or obtain a concrete input on failure, run the following
from the checkout. Substitute the harness name from the table as needed.

```sh
cargo kani --manifest-path .github/fork/kani/Cargo.toml --exact --harness timeout_discards_prefix -Z concrete-playback --concrete-playback print
cargo test --workspace --all-features burst_sync
```

## Scope and evidence

| Harness | Requirement | Bounds |
| --- | --- | --- |
| `complete_burst` | Only the eighth reply can finish. The returned slot must have a positive error no greater than any other positive error. Earlier slots win ties. No positive error means no sample. | Eight independent signed 64-bit errors, then one extra reply to check single emission |
| `timeout_discards_prefix` | Each shorter prefix requests another exchange. Timeout terminates immediately and discards every candidate. A subsequent matching reply cannot revive it. | Zero through seven matching replies with arbitrary signed errors, one timeout, one late reply |
| `stale_replies_do_not_count` | After a failed burst, a mismatched echo leaves each fresh slot pending. A stale sample with lower error cannot win. | One match and a timeout, then eight fresh exchanges with up to one mismatch per slot, 18 events in total |

Each loop runs at most eight times. The unwind bound is nine with Kani's
default unwinding assertions enabled. Cover witnesses exercise a last-slot
winner, a positive tie, no valid candidate, first and final timeouts and both
directions of timestamp mismatch. The proofs use no assumptions or stubs.

The payload is a slot identifier and the error is the signed result of
`max_error`. These checks do not prove timestamp arithmetic, distinguish
identical echoed timestamps, explore arbitrary traffic sequences or verify
wall-clock scheduling. The async caller owns the deadline, stops on disconnect
and submits the chosen sample to the clock filter. Keep the fake-clock and
loopback tests for those transitions, first state, warm recovery and pacing.
Physical sync and concurrent output lifetimes need separate tests.

## Reproduce the original fault

In a disposable worktree, change only the timeout branch of `observe` to
return `Next::Finish(self.best.take().map(|(_, sample)| sample))` instead of
discarding the candidate. Run the focused proof above. It must fail the
assertion that a timeout finishes without a sample. The counterexample with
errors `[-1, 0, 0, 0, 0, 1, 2]` and a missing eighth reply is preserved in
`burst_sync_final_timeout_discards_a_positive_minimum`. No verifier is
needed to replay that regression.

## Pilot audit

Initial evidence uses SDK `1a112bf` on macOS ARM64. All three harnesses
passed with seven of seven witnesses. The first run took 30.54 seconds and
the warm run 29.00 seconds, excluding setup. Record the exact checkout,
versions, runtime and any scope changes on subsequent runs.

1. **Specification — PASS.** Five isolated mutations failed their intended
   assertions. They kept the candidate on timeout, continued after timeout,
   counted a mismatched reply, picked the maximum or finished after seven
   matches. The unchanged implementation passed.
2. **Implementation — PASS for the shared decision.** The checker executes
   the production module. Its independent oracle compares the winning slot
   with every eligible input. Rust tests cover the SDK calling this code.
3. **Bounds — BOUNDED.** The table defines the event sequences and input
   domains. The proof does not extend to an unlimited number of bursts.
4. **Trusted components — DOCUMENTED.** Trust the Kani compiler, CBMC and
   their Rust models. The proof crate forbids unsafe code. Async I/O,
   clocks, conversion from timestamps and filter acceptance are outside it.

Maintenance is one dependency-free proof crate, a small report checker and
one optional CI job. Changes to the burst size, SDK module location, Kani
version or report format require review. The `spec.lock` digest covers the
three normalized proof functions. Review their assertions, bounds and
witnesses before updating the digest with `contract_digest` in
[verify.py](verify.py). Rerun the negative cases when the contract changes.
