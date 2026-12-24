"""Run the fork's Rust policy without changing the crate or upstream defaults."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
from collections import Counter

TARGET = 95
ROOT = Path.cwd()


def output(*args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True)


def added_lines(base):
    """Include local edits and new files. Read each diff separately for unusual paths."""
    changes = {}
    modified = output("git", "diff", "--name-only", "-z", "--no-renames", base, "--")
    for name in filter(None, modified.split("\0")):
        patch = output(
            "git",
            "--literal-pathspecs",
            "diff",
            "-U0",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            base,
            "--",
            name,
        )
        lines = set()
        for start, size in re.findall(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", patch, re.M):
            lines.update(range(int(start), int(start) + int(size or 1)))
        changes[Path(name)] = lines
    new = output("git", "ls-files", "-oz", "--exclude-standard")
    for name in filter(None, new.split("\0")):
        changes[Path(name)] = None
    return changes


def touched(changes, path, start, end):
    if changes is None:
        return True
    path = Path(os.path.relpath(path, ROOT))
    lines = changes.get(path, ())
    return lines is None or any(start <= line <= end for line in lines)


def lint_flags(policy, group):
    # Collect diagnostics at warning level so pre-existing findings can be separated.
    flags = []
    for name, setting in policy[group].items():
        level = setting["level"] if isinstance(setting, dict) else setting
        if level not in {"warn", "deny", "forbid"}:
            raise ValueError(f"Review new policy level {name}={level}")
        lint = name if group == "rust" else f"{group}::{name}"
        flags.extend(["--force-warn" if level == "forbid" else "-W", lint])
    return flags


def rust_findings(messages, changes):
    findings = set()
    total = 0
    for line in messages.splitlines():
        item = json.loads(line)
        if item["reason"] != "compiler-message":
            continue
        msg = item["message"]
        if msg["level"] != "warning":
            continue
        code = (msg.get("code") or {}).get("code", "warning")
        if code in {"unknown_lints", "renamed_and_removed_lints"}:
            raise ValueError(msg["message"])
        total += 1
        spans = [s for s in msg["spans"] if s["is_primary"]]
        if not spans and changes is None:
            findings.add(f"{code}: {msg['message']}")
        for span in spans:
            name, line_no = span["file_name"], span["line_start"]
            if touched(changes, name, line_no, span["line_end"]):
                findings.add(f"{name}:{line_no}: {code}: {msg['message']}")
    print(f"{total} warnings across all targets, {len(findings)} distinct findings in scope")
    return sorted(findings)


def lint(rust, changes):
    policy = tomllib.loads((rust / "Cargo.toml.example").read_text())["workspace"]["lints"]
    os.environ["CLIPPY_CONF_DIR"] = str(rust)
    common = ["--workspace", "--locked", "--all-features", "--message-format=json"]
    flags = lint_flags(policy, "rust") + lint_flags(policy, "clippy")
    clippy = output("cargo", "clippy", *common, "--all-targets", "--", *flags)
    os.environ["RUSTDOCFLAGS"] = " ".join(lint_flags(policy, "rustdoc"))
    docs = output("cargo", "doc", *common, "--no-deps", "--document-private-items")
    return sorted(set(rust_findings(clippy, changes) + rust_findings(docs, changes)))


def spelling(rust, changes):
    result = subprocess.run(
        [
            "typos",
            "--format",
            "json",
            "--hidden",
            "--exclude",
            ".git",
            "--exclude",
            "target",
            "--config",
            rust / ".typos.toml",
        ],
        stdout=subprocess.PIPE,
        text=True,
    )
    findings = []
    for line in result.stdout.splitlines():
        item = json.loads(line)
        if item["type"] == "binary_file":
            continue
        if item["type"] != "typo":
            raise RuntimeError(item)
        number = item.get("line_num")
        name = item["path"]
        if number is None or touched(changes, name, number, number):
            findings.append(f"{name}:{number}: check spelling of {item['typo']}")
    if result.returncode not in (0, 2):
        raise RuntimeError(f"typos failed ({result.returncode})")
    return findings


def line_coverage(lcov, changes):
    counts = {}
    for row in lcov.splitlines():
        if row.startswith("SF:"):
            name = Path(os.path.relpath(row[3:], ROOT))
        elif row.startswith("DA:"):
            line, hits = map(int, row[3:].split(",")[:2])
            counts[name, line] = counts.get((name, line), 0) + hits
    if not counts:
        raise ValueError("No instrumented lines in LCOV report")
    selected = {k: n for k, n in counts.items() if touched(changes, k[0], k[1], k[1])}
    missed = [f"{p}:{n}" for (p, n), hits in selected.items() if hits == 0]
    total = len(selected)
    covered = total - len(missed)
    if not total:
        print("No changed executable lines in the coverage report")
    else:
        print(f"Executable lines in scope: {covered}/{total} ({100 * covered / total:.2f}%)")
    if 100 * covered < TARGET * total:
        return [f"Coverage below {TARGET}%. Uncovered: " + ", ".join(missed[:40])]
    return []


def coverage(changes):
    report = Path("target/fork-coverage.lcov")
    report.parent.mkdir(exist_ok=True)
    subprocess.run(
        [
            "cargo",
            "llvm-cov",
            "--workspace",
            "--all-features",
            "--locked",
            "--lcov",
            "--output-path",
            report,
        ],
        check=True,
    )
    summary = output("cargo", "llvm-cov", "report", "--json", "--summary-only")
    totals = json.loads(summary)["data"][0]["totals"]
    errors = [] if changes is None else line_coverage(report.read_text(), changes)
    for metric in ("lines", "regions", "functions"):
        stats = totals[metric]
        if not stats["count"] or not stats["covered"]:
            raise ValueError(f"No executed {metric} in report")
        print(f"Whole project {metric}: {stats['percent']:.2f}% (target {TARGET}%)")
        if changes is None and stats["covered"] * 100 < stats["count"] * TARGET:
            errors.append(f"Whole project {metric} below {TARGET}%")
    return errors


def dependencies(directory, rust):
    """Keep the same scanners and policy on both sides, with no advisory exemptions."""
    findings = Counter()
    deny = subprocess.run(
        [
            "cargo",
            "deny",
            "--locked",
            "--config",
            rust / "deny.toml",
            "--format",
            "json",
            "check",
            "--hide-inclusion-graph",
        ],
        cwd=directory,
        capture_output=True,
        text=True,
    )
    reported = None
    for row in (deny.stdout + deny.stderr).splitlines():
        entry = json.loads(row)
        fields = entry["fields"]
        if entry["type"] == "summary":
            reported = sum(check["errors"] for check in fields.values())
        if entry["type"] == "log" and fields["level"] == "ERROR":
            raise RuntimeError(fields["message"])
        if fields.get("severity") == "error":
            rule = fields.get("advisory", {}).get("id", fields["code"])
            span = (fields.get("labels") or [{}])[0].get("span", "").splitlines()
            findings[f"{rule}: {fields['message']} {' '.join(span)}"] += 1
    # cargo-deny uses a bit mask for failed categories. Require a complete report.
    if (
        reported != findings.total()
        or bool(deny.returncode) != bool(findings)
        or deny.returncode < 0
    ):
        raise RuntimeError(f"cargo-deny failed in {directory} ({deny.returncode})")
    shear = subprocess.run(
        ["cargo", "shear", "--locked", "--deny-warnings", "--format", "json"],
        cwd=directory,
        stdout=subprocess.PIPE,
        text=True,
    )
    issues = json.loads(shear.stdout)["findings"]
    if shear.returncode and (shear.returncode != 1 or not issues):
        raise RuntimeError(f"cargo-shear failed in {directory} ({shear.returncode})")
    for issue in issues:
        findings[f"{issue['file']}: {issue['code']}: {issue['message']}"] += 1
    return findings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("standards", type=Path, help="checkout of the pinned full-lint repository")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--base", type=Path, help="clean checkout of the comparison commit")
    mode.add_argument("--full", action="store_true", help="enforce the entire inherited policy")
    args = parser.parse_args()
    rust = args.standards.resolve() / "rust"
    os.environ["RUSTUP_TOOLCHAIN"] = tomllib.loads((rust / "rust-toolchain.toml").read_text())[
        "toolchain"
    ]["channel"]
    changes = None
    previous = Counter()
    if args.base:
        base = output("git", "rev-parse", "HEAD", cwd=args.base).strip()
        if output("git", "status", "--porcelain", cwd=args.base):
            parser.error("comparison checkout must be clean")
        subprocess.run(["git", "merge-base", "--is-ancestor", base, "HEAD"], check=True)
        print(f"Comparing with {base}")
        changes = added_lines(base)
        previous = dependencies(args.base, rust)
    current = dependencies(ROOT, rust)
    for finding in sorted(previous & current):
        print(f"Inherited dependency finding: {finding}")
    errors = list((current - previous).elements())
    errors.extend(spelling(rust, changes))
    errors.extend(lint(rust, changes))
    errors.extend(coverage(changes))
    for error in errors[:100]:
        print(error, file=sys.stderr)
    print(f"Blocking findings: {len(errors)}")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
