"""Offline checks for incomplete proof results."""

import unittest

from verify import check_report, contract_digest, HERE


def successful_report():
    report = "Kani Rust Verifier 0.69.0 (cargo plugin)\n"
    for name, count in (
        ("complete_burst", 3),
        ("stale_replies_do_not_count", 2),
        ("timeout_discards_prefix", 2),
    ):
        report += f"Checking harness {name}...\n"
        report += " - Status: SATISFIED\n" * count
        report += "** 0 of 20 failed\n"
        report += f"** {count} of {count} cover properties satisfied\n"
        report += "VERIFICATION:- SUCCESSFUL\n"
    return report + "Complete - 3 successfully verified harnesses, 0 failures, 3 total."


class ProofReport(unittest.TestCase):
    def test_complete_run(self):
        check_report(successful_report())

    def test_partial_results_fail(self):
        full = successful_report()
        for invalid in (
            "",
            full.split("Complete -")[0],
            full.replace("complete_burst", "timeout_discards_prefix"),
            full.replace("0 of 20 failed", "1 of 20 failed", 1),
            full.replace("3 of 3 cover", "2 of 3 cover"),
            full.replace("SATISFIED", "UNSATISFIABLE", 1),
            full.replace("SUCCESSFUL", "FAILED", 1),
        ):
            with self.subTest(report=invalid), self.assertRaises(ValueError):
                check_report(invalid)

    def test_weaker_contract_changes_the_digest(self):
        source = (HERE / "proofs.rs").read_text()
        weakened = source.replace("errors[index] > 0", "errors[index] >= 0")
        self.assertNotEqual(contract_digest(source), contract_digest(weakened))
