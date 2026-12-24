# Fork quality checks

[Fork quality](../workflows/fork-quality.yml) runs only in `PhillipChaffee/sendspin-rs`.
The SDK keeps its upstream Cargo manifest, compiler defaults, and workflows.
The extra job uses [full-lint at 8b2d924](https://github.com/PhillipChaffee/full-lint/tree/8b2d924b2381f85a6477b34df284528cc8d1b5c3/rust)
for the Rust version, lint tables, Clippy configuration, dependency and spelling
policies, and tool versions.

## What fails a check

| Check | Pull requests and pushes to main | Manual workflow run |
| --- | --- | --- |
| Clippy, rustc and rustdoc | Primary diagnostic spans touching added or modified lines | Whole tree, including diagnostics without spans |
| Coverage | At least 95% of changed executable lines reported by LLVM | At least 95% each for lines, regions and functions |
| Dependencies | Additional cargo-deny and cargo-shear findings compared with the base | All findings |
| Spelling | Changed lines and filename findings | All findings |
| Workflow lint, secret scan and test execution | Any failure | Any failure |

The extra checks cover all Cargo features. The existing tests, formatting and
Clippy jobs still apply. The fork loads stricter lints as diagnostics so it can
evaluate them by source location. This includes pedantic, nursery, documentation,
panic, and unsafe-code checks. Unchanged warnings are counted. A manual run
also checks inherited debt and is expected to fail until that debt is resolved.

Coverage is measured on the runner's compiled code. A documentation-only change
can have no executable lines. An empty report fails. Platform-specific paths
outside the build still need their own tests. CI generates a lockfile once per
checkout and uses locked builds for the checks. The SDK ignores Cargo.lock, so
the dependency graph can change between runs. Inherited advisories are printed
for review even when they do not increase the finding count.

## Run locally

Use Python 3.11+, Rust 1.98.0 with Clippy and llvm-tools-preview, and the pinned
versions of cargo-llvm-cov, cargo-deny, cargo-shear and typos from
[tools/install.sh](https://github.com/PhillipChaffee/full-lint/blob/8b2d924b2381f85a6477b34df284528cc8d1b5c3/tools/install.sh).
The installer targets Linux x86-64. Install the corresponding native tools on
other systems. The workflow also runs actionlint and Gitleaks.

Run these commands from the SDK worktree. Use a clean sibling checkout at the
comparison commit and a sibling full-lint checkout at the workflow pin. Both SDK
checkouts need a Cargo.lock. Generate one with `cargo +1.98.0 generate-lockfile`
where missing.

```sh
python3 -B -m unittest discover -s .github/fork
python3 -Bu .github/fork/check.py ../full-lint --base ../base
python3 -Bu .github/fork/check.py ../full-lint --full
```

The comparison includes uncommitted changes. The base must be an ancestor of the
candidate. Review dependency findings, coverage totals and failing file locations
in the job log. Fix missing tools or broken reports before interpreting results.

## Contribute upstream

Start each SDK topic from a clean `upstream/main` in its own linked worktree.
Run the check script by path from that topic's root, for example
`python3 -Bu ../fork-policy/.github/fork/check.py ../full-lint --base ../base`.
Keep this directory and the fork workflow on the fork's main branch. If a fix
started there, cherry-pick only the SDK and test commits onto the upstream topic.
Check `git diff --stat upstream/main...HEAD` before submitting it.
