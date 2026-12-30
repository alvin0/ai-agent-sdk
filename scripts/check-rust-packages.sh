#!/usr/bin/env bash
# Verify both unpublished crates together. Never resolve one against a previously published SDK.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-target}")
# The checkout's toolchain override must also apply in the isolated project.
active=$(rustup show active-toolchain)
export RUSTUP_TOOLCHAIN=${active%% *}
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
case "$temp/" in "$PWD/"*) echo 'Use a temporary directory outside the checkout' >&2; exit 1;; esac
bin="$temp/bin"
mkdir "$bin"
# Preserve any Cargo build coordinator selected by the caller. Its shell needs bash and flock.
for tool in cargo bash flock cc ar as ld ranlib; do
  ln -s "$(command -v "$tool")" "$bin/$tool"
done
for tool in rustc rustdoc; do
  ln -s "$(rustup which "$tool")" "$bin/$tool"
done
python=$(command -v python3)
args=()
if [[ ${SDK_PACKAGE_ALLOW_DIRTY:-0} == 1 ]]; then args+=(--allow-dirty); fi
(
  export PATH="$bin"
  unset RUST_AGENT_FIXTURE
  for js in node nodejs npm pnpm tsc deno; do
    if command -v "$js"; then exit 1; fi
  done
  cargo package --locked -p ai-agent-sdk-core -p ai-agent-sdk "${args[@]}"
  "$python" scripts/test-rust-packages.py "$temp"
)
