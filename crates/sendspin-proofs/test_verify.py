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
