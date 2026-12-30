#!/usr/bin/env bash
set -euo pipefail
root="$PWD"
base=.temp/typescript-sdk-v0.1.19
specs=(tests/unit/rust-host/upgrade-*.spec.ts)
mkdir -p "$base/tests/unit/rust-host"
cp tests/unit/rust-host/*-fixture.ts "${specs[@]}" "$base/tests/unit/rust-host/"
export RUST_AGENT_FIXTURE="$root/rust/consumer/tests/parity.json"
cd "$base"
pnpm exec vitest run --maxWorkers=2 "${specs[@]}"
