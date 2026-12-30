#!/usr/bin/env bash
set -euo pipefail
case "$CHECK_NAME" in
  fmt)
    node scripts/check-rust-boundaries.mjs
    node --test scripts/test-rust-boundaries.mjs
    cargo fmt --all -- --check
    rustfmt --edition 2024 --check scripts/rust-typegen/main.rs rust/core/src/public_types/support/symbols.rs
    node scripts/generate-public-types.mjs --check
    ;;
  workspace) cargo clippy --locked --workspace --all-targets -- -D warnings ;;
  host) cargo clippy --locked -p ai-agent-sdk --all-features --all-targets -- -D warnings ;;
  consumer)
    cargo clippy --locked --manifest-path rust/consumer/Cargo.toml --all-targets -- -D warnings
    bash scripts/check-rust-standalone.sh
    node scripts/check-rust-parity.mjs --rust
    ;;
  packages) bash scripts/check-rust-packages.sh ;;
  default) cargo test --locked -p ai-agent-sdk ;;
  sandbox) cargo test --locked --workspace --features ai-agent-sdk/companion-sandbox ;;
  all-features)
    python3 scripts/check-rust-test-targets.py --self-test
    python3 scripts/check-rust-test-targets.py
    ;;
  wasm-target)
    args=(--locked -p ai-agent-sdk-core -p ai-agent-sdk-wasm --target wasm32-unknown-unknown)
    cargo clippy "${args[@]}" --all-targets -- -D warnings
    cargo test "${args[@]}" --no-run
    cargo clippy --locked -p ai-agent-sdk-wasm --all-features --target wasm32-unknown-unknown -- -D warnings
    ;;
  core-[123]|wasm-[123])
    package="ai-agent-sdk-${CHECK_NAME%-*}"
    part=${CHECK_NAME##*-}
    args=(-p "$package" --no-default-features)
    if [[ $package == ai-agent-sdk-wasm ]]; then args+=(--target wasm32-unknown-unknown); fi
    # Partition the bare crate and all features. Never unify two features for this gate.
    features=$(cargo metadata --locked --no-deps --format-version 1 |
      jq -er --arg package "$package" '.packages[] | select(.name == $package) | .features | keys[]')
    index=0
    for feature in '' $features; do
      group=$((index % 3 + 1))
      index=$((index + 1))
      if [[ $part != "$group" ]]; then continue; fi
      echo "Checking $package with ${feature:-no features}"
      cargo clippy --locked "${args[@]}" --features "$feature" --all-targets -- -D warnings
      if [[ $package == ai-agent-sdk-wasm ]]; then
        cargo test --locked "${args[@]}" --features "$feature" --no-run
      fi
    done
    ;;
  deny)
    cargo install --locked cargo-deny --version 0.20.2
    cargo deny --locked check
    ;;
  *) echo "Unknown check $CHECK_NAME" >&2; exit 1 ;;
esac
