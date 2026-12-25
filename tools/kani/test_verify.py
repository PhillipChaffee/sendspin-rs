"""Offline checks for incomplete proof results."""

import unittest

from verify import check_report, HARNESSES


def successful_report():
    report = "Kani Rust Verifier 0.69.0 (cargo plugin)\n"
    for name, count in HARNESSES.items():
        report += f"Checking harness audio::proofs::{name}...\n"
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
            full.replace("Complete -", "Checking harness audio::proofs::extra...\nComplete -"),
            full.replace("audio::proofs::ramp_never_panics", "ramp_never_panics"),
            full.replace("0 of 20 failed", "1 of 20 failed", 1),
            full.replace("3 of 3 cover", "2 of 3 cover"),
            full.replace("SATISFIED", "UNSATISFIABLE", 1),
            full.replace("SUCCESSFUL", "FAILED", 1),
        ):
            with self.subTest(report=invalid), self.assertRaises(ValueError):
                check_report(invalid)
