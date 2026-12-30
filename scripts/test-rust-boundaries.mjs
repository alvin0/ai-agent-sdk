import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import { measureCoreDebt } from './measure-core-debt.mjs'

const checker = fileURLToPath(new URL('./check-rust-boundaries.mjs', import.meta.url))
const repo = dirname(dirname(checker))
const { allowed } = measureCoreDebt(repo)

function copy(root, path) {
  const target = join(root, path)
  mkdirSync(dirname(target), { recursive: true })
  copyFileSync(join(repo, path), target)
}

function fixture(testContext) {
  const root = mkdtempSync(join(tmpdir(), 'sdk-rust-boundaries-'))
  testContext.after(() => rmSync(root, { recursive: true, force: true }))
  for (const path of ['Cargo.toml', 'Cargo.lock', 'packages/core/package.json']) copy(root, path)
  for (const { file } of allowed) copy(root, `packages/core/src/${file}`)
  for (const crate of ['core', 'host', 'native', 'wasm']) {
    copy(root, `rust/${crate}/Cargo.toml`)
    const directory = join(root, 'rust', crate, 'src')
    mkdirSync(directory)
    const source = crate === 'native' ? '' : '#![forbid(unsafe_code)]\n'
    writeFileSync(join(directory, 'lib.rs'), source)
  }
  return root
}

function check(root) {
  const result = spawnSync(process.execPath, [checker], { cwd: root, encoding: 'utf8' })
  if (result.error) throw result.error
  return result
}

test('workspace lint inheritance and reviewed exceptions pass', (context) => {
  const root = fixture(context)
  const cast = '#[expect(clippy::cast_sign_loss, reason = "input is checked before casting")]\n'
  const binding = '#[expect(deprecated, reason = "the engine exposes typed view metadata here")]\n'
  writeFileSync(join(root, 'rust/core/src/cast.rs'), cast)
  writeFileSync(join(root, 'rust/native/src/typed_array.rs'), binding)
  const result = check(root)
  assert.equal(result.status, 0, result.stderr)
})

test('the host must keep QuickJS optional', (context) => {
  const root = fixture(context)
  const path = join(root, 'rust/host/Cargo.toml')
  const manifest = readFileSync(path, 'utf8')
    .replace('rquickjs = { version = "=0.15.0", optional = true }', 'rquickjs = { version = "=0.15.0" }')
    .replace('code-mode-quickjs = ["dep:rquickjs"]', 'code-mode-quickjs = []')
  writeFileSync(path, manifest)
  const result = check(root)
  assert.equal(result.status, 1)
  assert.match(result.stderr, /needs optional rquickjs/)
})

test('the default host must not enable QuickJS directly or transitively', (context) => {
  const root = fixture(context)
  const path = join(root, 'rust/host/Cargo.toml')
  const manifest = readFileSync(path, 'utf8')
  for (const features of ['["code-mode-quickjs"]', '["bridge"]\nbridge = ["code-mode-quickjs"]', '["dep:rquickjs"]']) {
    writeFileSync(path, manifest.replace('default = []', 'default = ' + features))
    const result = check(root)
    assert.equal(result.status, 1)
    assert.match(result.stderr, /must not enable QuickJS by default/)
  }
})

test('Cargo members cannot opt out of workspace lint policy', (context) => {
  const root = fixture(context)
  const path = join(root, 'rust/native/Cargo.toml')
  const manifest = readFileSync(path, 'utf8').replace(/\[lints\]\s*workspace\s*=\s*true/, '')
  writeFileSync(path, manifest)
  const result = check(root)
  assert.equal(result.status, 1)
  assert.match(result.stderr, /ai-agent-sdk-native must inherit workspace lints/)
})

test('portable crates must forbid unsafe code', (context) => {
  const root = fixture(context)
  writeFileSync(join(root, 'rust/wasm/src/lib.rs'), '#![deny(unsafe_code)]\n')
  const result = check(root)
  assert.equal(result.status, 1)
  assert.match(result.stderr, /ai-agent-sdk-wasm must forbid unsafe code/)
})

test('public async trait expectation is scoped to the portable host contract', (context) => {
  const root = fixture(context)
  const path = join(root, 'rust/core/src/io.rs')
  const attribute = '#[expect(async_fn_in_trait, reason = "host futures are local")]\n'
  writeFileSync(path, attribute + 'pub trait ByteStream {}\n' + attribute + 'pub trait Host {}\n')
  const accepted = check(root)
  assert.equal(accepted.status, 0, accepted.stderr)
  writeFileSync(path, attribute + 'pub trait Unreviewed {}\n')
  const rejected = check(root)
  assert.equal(rejected.status, 1)
  assert.match(rejected.stderr, /rust\/core\/src\/io\.rs:1 weakens lints in source/)
})

test('active, conditional, and unreasoned lint relaxations are rejected', (context) => {
  const root = fixture(context)
  const cases = [
    '#[allow(clippy::too_many_lines)]',
    '#[cfg_attr(test, warn(unsafe_code))]',
    '#[expect(clippy::too_many_arguments, reason = "legacy")]',
    '#[cfg_attr(test, expect(unsafe_code, reason = "legacy"))]',
    '#[expect(clippy::cast_sign_loss)]',
    '#[expect(clippy::cast_sign_loss, reason = " ")]',
    '#[expect(deprecated, reason = "outside the binding")]',
  ]
  writeFileSync(join(root, 'rust/core/src/relaxed.rs'), cases.join('\n'))
  const result = check(root)
  assert.equal(result.status, 1)
  assert.equal((result.stderr.match(/weakens lints in source/g) ?? []).length, cases.length, result.stderr)
})

test('the shell inventory rejects a stale entry', (context) => {
  const root = fixture(context)
  rmSync(join(root, 'packages/core/src', allowed[0].file))
  const result = check(root)
  assert.equal(result.status, 1)
  assert.match(result.stderr, /stale allowlist/)
})
