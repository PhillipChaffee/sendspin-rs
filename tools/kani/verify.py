"""Run the audio proofs and reject missing, partial or vacuous reports."""

import os
from pathlib import Path
import re
import signal
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
# Each harness in src/audio/proofs.rs, with the reachability checks it must satisfy.
HARNESSES = {
    "duration_never_overflows": 2,
    "plan_never_exceeds_the_speed_limit": 3,
    "soft_limit_is_thirty_six_milliseconds": 1,
    "ramp_never_panics": 1,
}
KANI = "0.69.0"


def check_report(report):
    """Kani's success status alone does not guarantee all covers were reached."""
    if f"Kani Rust Verifier {KANI} (cargo plugin)" not in report.splitlines():
        raise ValueError("Unexpected Kani version")
    runs = re.split(r"(?m)^Checking harness audio::proofs::(\w+)\.\.\.\s*$", report)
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
    start = time.monotonic()
    run = subprocess.Popen(
        ["cargo", "kani", "--output-format", "regular"],
        cwd=ROOT,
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
