#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p test-results
export AETHER_TRACE="$PWD/test-results/harbor.jsonl"
export CARGO_PROFILE_TEST_DEBUG=0
# Optimize workspace algorithms. Keep dependency builds small for the headless harness.
cargo --config 'profile.dev.package."*".opt-level=0' --config 'profile.dev.opt-level=2' test -p shipwright --lib harbor_profile -- --ignored --test-threads=1 --nocapture
python3 scripts/profile-summary.py "$AETHER_TRACE"
