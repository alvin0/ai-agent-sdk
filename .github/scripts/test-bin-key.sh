#!/usr/bin/env bash
# Invoked on a fresh checkout after selecting the pinned toolchain. Git tree entries
# include paths and modes, so a rename, a deletion or an embedded file changes the key.
set -euo pipefail
sources=(rust Cargo.toml Cargo.lock .cargo rust-toolchain rust-toolchain.toml
  scripts/{build-rust-artifacts.mts,generate-public-types.mjs,rust-build,rust-typegen}
  .github/workflows/ci.yml .github/scripts/test-bin-key.sh)
for input in Cargo.lock Cargo.toml rust/{core,native,wasm}/Cargo.toml scripts/build-rust-artifacts.mts; do
  test -s "$input"
done
git diff --quiet HEAD -- "${sources[@]}"
{
  git ls-tree -r -z HEAD -- "${sources[@]}"
  rustc -vV
  cargo --version
  node --version
  cc --version
  ld --version
  # The workflow also pins wasm-bindgen and the target, OS, architecture and profiles.
  env | LC_ALL=C sort | grep -E '^(CARGO_|RUST|CC=|CXX=|CFLAGS=|CXXFLAGS=|LDFLAGS=|ImageOS=|ImageVersion=)'
} | sha256sum | cut -d' ' -f1
