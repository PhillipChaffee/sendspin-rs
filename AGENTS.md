# Working on the Sendspin-RS fork

Keep the fork usable while upstream reviews changes. The [system tracker](https://github.com/PhillipChaffee/sendspin-rs/issues/1)
records what the receiver still needs. Keep this file and the extra quality
checks on the fork.

## Start each task

1. Check the fork issue, the relevant specification revision, the
   [upstream roadmap](https://github.com/Sendspin/backlog/issues/76), and open
   issues and PRs. Retest overlapping work before writing another fix.
2. Verify that `origin` is `PhillipChaffee/sendspin-rs` and `upstream` is
   `Sendspin/sendspin-rs`. Inspect `git worktree list --porcelain` and
   `git branch -vv` before making changes. Respect existing claims and leave
   other checkouts and uncommitted work intact.
3. Fetch the relevant main branches. Create a linked worktree from the
   latest `origin/main` for each fork issue, for example
   `git worktree add --no-track -b issue-2-clock-timeout ../sdk-2 origin/main`.
   Never edit the main checkout. Keep independent changes on separate branches.
4. For substantial upstream work, prepare a short scope proposal first.
   Confirm ownership, dependencies and timing with maintainers before investing
   in a large change. Show the user the proposed upstream message or PR and
   obtain approval before posting it.

## Prove the change

- Reproduce the failure on a recorded revision. Keep a deterministic regression
  with each fix. Record the failing observation, implement the smallest change
  that meets the spec, then run the same test again. Avoid unrelated cleanup.
- Start with synthetic data, memory outputs, disposable identities and loopback.
  Keep live playback, discovery and capture out of automated tests. Obtain
  permission for live tests and keep device details and secrets out of reports.
- Run focused tests and confirm the intended cases actually executed. Run
  `cargo make verify` (requires cargo-make and cargo-nextest), upstream CI's
  `cargo test --workspace --all-features`, and the
  [fork checks](.github/fork/README.md). Record exact versions, commands,
  outcomes and missing coverage. Treat skipped or incomplete runs explicitly.
- Use ordinary Rust regressions for upstream fixes. Propose Proptest, Kani
  and Loom separately, each with a caught failure, replay instructions and
  measured CI cost. Keep Kani and Loom opt-in. If upstream declines a tool,
  maintain it on the fork or run it locally against the same SDK revision.
- Keep DAC selection, volume limits, service recovery and room integration in
  the receiver. Reduce suspected library failures to a small SDK reproducer.

## Review and contribute

1. Keep SDK fixes and portable tests separate from fork policy and tooling.
   Open a focused review PR against the fork's `main` when authorized.
   Use a conventional title with the real issue number for the target repo,
   including stacked PRs. Verify the saved title, base, head and diff on GitHub.
   Link related work and reserve closing keywords for fully resolved issues.
2. Include the reproduction, spec reference, rationale, before and after
   results, compatibility impact and remaining gaps. Review the diff and CI.
   Merge into the fork only with authorization and passing required checks.
3. For an upstream contribution, create a fresh linked worktree from the latest
   `upstream/main`. Use the upstream issue number in the branch name.
   Cherry-pick only the relevant SDK and regression commits. Inspect
   `git diff --stat upstream/main...HEAD` and the complete patch. Rerun
   verification there, including peer interoperability for wire changes.
4. Push the topic to `origin` and target `Sendspin/sendspin-rs:main` only
   after the user approves the upstream submission. Never submit fork main.
   Keep each proposal independently reviewable and respond to reviewer feedback
   on the same topic.
5. After upstream merges, compare its final behavior with the fork, including
   squash merges. Sync through a reviewed fork PR, reconcile duplicate changes,
   retain regressions and rerun the checks. Update the tracker with the tested
   revision and any remaining system validation.
