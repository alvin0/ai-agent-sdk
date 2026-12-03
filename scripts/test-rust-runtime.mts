import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import { platforms, runtimePackages, workspace } from './rust-build/common.mts'

const [backend, ...filters] = process.argv.slice(2)
if ((backend !== 'native' && backend !== 'wasm') || filters.some(filter => filter.startsWith('-'))) {
  throw new Error('Usage: test-rust-runtime.mts <native|wasm> [test-file-filter ...]')
}

function libcFamily(): 'glibc' | 'musl' | undefined {
  if (process.platform !== 'linux') return undefined
  const report = process.report.getReport() as {
    header?: { glibcVersionRuntime?: string; glibcVersionCompiler?: string }
  }
  return report.header?.glibcVersionRuntime || report.header?.glibcVersionCompiler ? 'glibc' : 'musl'
}

function nativeBinary(): string {
  const libc = libcFamily()
  const platform = platforms.find(value =>
    value.os === process.platform && value.cpu === process.arch && value.libc === libc)
  if (!platform) throw new Error(`Unsupported Native test host: ${process.platform}/${process.arch}`)
  return resolve(workspace, 'rust/npm', platform.suffix, 'sdk.node')
}

const addon = backend === 'native' ? nativeBinary() : undefined
const artifacts = addon ? [addon] : runtimePackages.flatMap(({ wasmStage }) =>
  ['sdk.js', 'sdk_bg.wasm'].map(file => resolve(wasmStage, file)))
for (const artifact of artifacts) {
  if (!existsSync(artifact)) throw new Error(`Missing ${artifact}. Run node scripts/build-rust-artifacts.mts first.`)
}

const temp = mkdtempSync(resolve(tmpdir(), 'sdk-rust-tests-'))
const observations = resolve(temp, 'dispatch.jsonl')
writeFileSync(observations, '')

try {
  const result = spawnSync(process.execPath, [
    resolve(workspace, 'node_modules/vitest/vitest.mjs'), 'run',
    '--config', resolve(workspace, 'scripts/vitest-rust.config.mts'), ...filters,
  ], {
    cwd: workspace,
    stdio: 'inherit',
    env: {
      ...process.env,
      SDK_TEST_RUST_BACKEND: backend,
      SDK_TEST_RUST_ADDON: addon,
      SDK_TEST_RUST_DISPATCH: observations,
    },
  })
  if (result.error) throw result.error
  process.exitCode = result.status ?? 1
  const totals = readFileSync(observations, 'utf8').split('\n').filter(Boolean)
    .map(line => JSON.parse(line) as Record<string, number>)
    .reduce((sum, next) => {
      for (const [slug, count] of Object.entries(next)) sum[slug] = (sum[slug] ?? 0) + count
      return sum
    }, {} as Record<string, number>)
  console.log(`Rust ${backend} calls: ${runtimePackages.map(({ slug }) => `${slug}=${totals[slug] ?? 0}`).join(', ')}`)
  if (process.exitCode === 0 && filters.length === 0) {
    for (const { slug } of runtimePackages) {
      if ((totals[slug] ?? 0) === 0) throw new Error(`The suite did not exercise the ${slug} ${backend} ABI.`)
    }
  }
} finally {
  rmSync(temp, { recursive: true, force: true })
}
