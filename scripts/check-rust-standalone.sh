#!/usr/bin/env bash
# Compile a separate Cargo workspace without a JavaScript toolchain on PATH.
set -euo pipefail
cd "$(dirname "$0")/../rust/consumer"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} CARGO_PROFILE_DEV_DEBUG=0
bin=$(mktemp -d)
trap 'rm -f "$bin"/{cargo,rustc,rustdoc,cc,ar,as,ld,ranlib}; rmdir "$bin"' EXIT
for tool in cargo rustc rustdoc; do
  ln -s "$(rustup which "$tool")" "$bin/$tool"
done
# cc invokes the assembler and linker. C dependencies use ar to build archives.
for tool in cc ar as ld ranlib; do
  ln -s "$(command -v "$tool")" "$bin/$tool"
done
(
  export PATH="$bin"
  for js in node nodejs pnpm npm tsc; do
    if command -v "$js"; then exit 1; fi
  done
  cargo test --locked
)
tree=$(PATH="$bin" cargo tree --locked -e normal)
printf '%s\n' "$tree"
if grep -Eq '(^|[[:space:]])(napi(-[^ ]*)?|wasm-bindgen(-[^ ]*)?|js-sys|web-sys) v' <<<"$tree"; then
  echo 'Found a JavaScript binding dependency in the standalone graph' >&2
  exit 1
fi
