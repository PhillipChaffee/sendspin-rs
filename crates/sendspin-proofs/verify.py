"""Run the audio proofs and reject missing, partial or vacuous reports."""

import hashlib
import json
import os
from pathlib import Path
import re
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


def contract_digest(source):
    """Hash the top-level Kani functions in spec.lock's normalized form."""
    code = re.sub(r"//[^\n]*", "", source)
    blocks = re.findall(r"(?ms)^#\[kani::proof\].*?^}", code)
    if len(blocks) != len(HARNESSES):
        raise ValueError("Unexpected proof count")
    contracts = "\n".join("KANI_HARNESS: " + " ".join(b.split()) for b in blocks)
    return hashlib.sha256(contracts.encode()).hexdigest()


def check_inputs():
    source = (HERE / "src" / "lib.rs").read_text()
    lock = json.loads((HERE / "spec.lock").read_text())
    if contract_digest(source) != lock["contract_asts"]["src/lib.rs"]:
        raise ValueError("Proof contract changed. Review before updating spec.lock")
    for module in MODULES:
        if f'#[path = "../../../src/audio/{module}.rs"]\nmod {module};' not in source:
            raise ValueError(f"Expected the SDK {module} module")
    if "#![forbid(unsafe_code)]" not in source or re.search(
        r"kani\s*::\s*(stub|stub_verified)\b", source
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
    run = subprocess.run(
        ["cargo", "kani", "--output-format", "regular"],
        cwd=HERE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=600,
    )
    try:
        run.check_returncode()
        check_report(run.stdout)
    except (ValueError, subprocess.CalledProcessError):
        print(run.stdout)
        raise
    for line in run.stdout.splitlines():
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
