#!/usr/bin/env bash
# The only inputs in this directory are the package job's smoke application and two .crate archives.
set -euo pipefail
cd "$(dirname "$0")"
for js in node nodejs npm pnpm yarn deno bun tsc wasm-pack; do
  if command -v "$js"; then
    echo "Unexpected JavaScript command on clean runner: $js" >&2
    exit 1
  fi
done
for package in host core; do
  mkdir "$package"
  tar -xzf "$package.crate" --strip-components=1 -C "$package"
done
cd app
for profile in debug release; do
  flags=(--locked)
  if [[ $profile == release ]]; then flags+=(--release); fi
  cargo build "${flags[@]}"
  cargo test "${flags[@]}"
  cargo run "${flags[@]}"
done
