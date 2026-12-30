#!/usr/bin/env bash
set -euo pipefail
root="$PWD"
base=.temp/typescript-sdk-v0.1.19
specs=(tests/unit/rust-host/upgrade-*.spec.ts)
mkdir -p "$base/tests/unit/rust-host/__snapshots__"
cp tests/unit/rust-host/__snapshots__/upgrade-*.snap "$base/tests/unit/rust-host/__snapshots__/"
cp tests/unit/rust-host/*-fixture.ts "${specs[@]}" "$base/tests/unit/rust-host/"
export RUST_AGENT_FIXTURE="$root/rust/consumer/tests/parity.json"
cd "$base"
# Reference root dependencies omit some providers. Resolve them from this checkout only.
node --input-type=module <<'JS'
import { existsSync, mkdirSync, readFileSync, readdirSync, symlinkSync } from 'node:fs'
import { resolve } from 'node:path'
mkdirSync('node_modules/@alvin0', { recursive: true })
for (const dir of readdirSync('packages')) {
  const pkg = resolve('packages', dir)
  const { name } = JSON.parse(readFileSync(resolve(pkg, 'package.json'), 'utf8'))
  const link = resolve('node_modules', name)
  if (name.startsWith('@alvin0/') && !existsSync(link)) symlinkSync(pkg, link, 'dir')
}
JS
node node_modules/vitest/vitest.mjs run --maxWorkers=2 "${specs[@]}"
