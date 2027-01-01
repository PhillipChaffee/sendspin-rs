#!/bin/sh
# Runs every Kani proof. `cargo kani` also passes a proof whose assertions or covers are never
# reached, and one run with checks switched off, so this reads its results and refuses both.
set -eu
cd "$(dirname "$0")/../.."

results=$(mktemp)
trap 'rm -f "$results"' EXIT
cargo kani -j --output-format terse -Z export-json --export-json "$results"

jq -e --argjson proofs "$(grep -rhF '#[kani::proof]' src | wc -l)" '
  (.configuration.checks | .overflow and .assertion_reach_checks and (.prove_safety_only | not))
  and (.harnesses | length == $proofs and all(.[];
    .name as $name | .n_failed == 0 and .covers.total > 0
      and (.covers.satisfied | length) == .covers.total
      and all(.checks.unreachable[]; startswith($name) | not)))
' "$results" > /dev/null || { echo "a proof did not run, or did not reach everything it states" >&2; exit 1; }
