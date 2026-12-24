"""Offline policy boundary tests. No Rust toolchain or audio device required."""

import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

import check


class ChangeScope(unittest.TestCase):
    def test_modified_deleted_and_untracked(self):
        with patch.object(
            check,
            "output",
            side_effect=[
                "src/with space.rs\0",
                "@@ -2 +2,2 @@\n@@ -8,3 +9,0 @@\n@@ -15 +14 @@",
                "new.rs\0",
            ],
        ):
            changes = check.added_lines("base")
        self.assertEqual(changes[Path("src/with space.rs")], {2, 3, 14})
        self.assertTrue(check.touched(changes, "new.rs", 15, 15))
        self.assertFalse(check.touched(changes, "other.rs", 1, 20))

    def test_only_overlapping_primary_diagnostics_block(self):
        diagnostic = json.dumps(
            {
                "reason": "compiler-message",
                "message": {
                    "level": "warning",
                    "code": {"code": "missing_docs"},
                    "message": "missing documentation",
                    "spans": [
                        {
                            "file_name": "src/lib.rs",
                            "line_start": 2,
                            "line_end": 4,
                            "is_primary": True,
                        }
                    ],
                },
            }
        )
        self.assertEqual(check.rust_findings(diagnostic, {Path("src/lib.rs"): {5}}), [])
        self.assertTrue(check.rust_findings(diagnostic, {Path("src/lib.rs"): {3}}))
        self.assertTrue(check.rust_findings(diagnostic, None))

    def test_unknown_policy_levels_are_not_skipped(self):
        with self.assertRaises(ValueError):
            check.lint_flags({"rust": {"missing_docs": "allow"}}, "rust")


class Coverage(unittest.TestCase):
    def test_exact_threshold_and_one_line_below(self):
        report = "SF:src/test.rs\n" + "".join(f"DA:{n},1\n" for n in range(1, 20))
        report += "DA:20,0\nDA:21,0\nend_of_record\n"
        self.assertFalse(check.line_coverage(report, {Path("src/test.rs"): set(range(1, 21))}))
        self.assertTrue(check.line_coverage(report, None))

    def test_combines_repeated_records_and_absolute_paths(self):
        report = f"SF:{Path.cwd()}/src/a.rs\nDA:3,0\nend_of_record\nSF:src/a.rs\nDA:3,1\n"
        self.assertFalse(check.line_coverage(report, None))

    def test_no_changed_executable_lines_is_distinct_from_missing_data(self):
        self.assertFalse(check.line_coverage("SF:a.rs\nDA:1,0", {}))
        with self.assertRaises(ValueError):
            check.line_coverage("", {})


class DependencyScan(unittest.TestCase):
    @patch.object(subprocess, "run")
    def test_incomplete_scan_cannot_pass_as_clean(self, run):
        run.return_value = subprocess.CompletedProcess([], 0, "", "")
        with self.assertRaises(RuntimeError):
            check.dependencies(Path("."), Path("rust"))

    @patch.object(subprocess, "run")
    def test_new_advisory_blocks_even_when_a_different_one_disappears(self, run):
        def scans(identifier):
            diagnostic = {
                "type": "diagnostic",
                "fields": {
                    "code": "vulnerability",
                    "message": "example",
                    "advisory": {"id": identifier},
                    "severity": "error",
                    "labels": [{"span": "example 1.0"}],
                },
            }
            summary = {"type": "summary", "fields": {"advisories": {"errors": 1}}}
            return [
                subprocess.CompletedProcess(
                    [], 1, "", json.dumps(diagnostic) + "\n" + json.dumps(summary)
                ),
                subprocess.CompletedProcess([], 0, '{"findings": []}', ""),
            ]

        run.side_effect = scans("old") + scans("new")
        base = check.dependencies(Path("."), Path("rust"))
        head = check.dependencies(Path("."), Path("rust"))
        self.assertEqual((head - base).total(), 1)
        self.assertFalse(head - head)
