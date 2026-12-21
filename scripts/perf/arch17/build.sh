#!/usr/bin/env bash
set -euo pipefail
space() {
  df -h /
  du -sh target
  (( $(df -Pk / | awk 'NR==2{print $4}') >= 12582912 ))
}
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$PWD/target"
python3 scripts/perf/arch17/profile.py
mkdir -p target/a17/packages/core
ln -sfn "$PWD/packages/core/dist" target/a17/packages/core/dist
p=target/a17/profile/Cargo.toml
space
cargo build --offline --manifest-path $p --profile profiling -p ai-agent-sdk-native --target x86_64-unknown-linux-gnu
cp target/x86_64-unknown-linux-gnu/profiling/libai_agent_sdk_native.so target/a17/sdk.node
space
cargo build --offline --manifest-path $p --profile heapwasm -p ai-agent-sdk-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-name sdk --out-dir target/a17/sdk-wasm target/wasm32-unknown-unknown/heapwasm/ai_agent_sdk_wasm.wasm
node --input-type=module -e 'import {specializeCoreImports} from "./scripts/rust-build/wasm-imports.mts";specializeCoreImports("target/a17/sdk-wasm/sdk.js")'
