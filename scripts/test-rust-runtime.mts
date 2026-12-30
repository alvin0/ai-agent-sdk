import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import { requireDispatch, saveDispatch } from './rust-build/suite-coverage.mts'
import { parseArgs } from 'node:util'
import { platforms, runtimePackages, workspace } from './rust-build/common.mts'

const [backend, ...args] = process.argv.slice(2)
if (backend !== 'native' && backend !== 'wasm') {
  throw new Error('Usage: test-rust-runtime.mts <native|wasm> [test-file-filter ...] [-t <test-name-pattern>]')
}
const { positionals: filters, values } = parseArgs({
  args,
  allowPositionals: true,
  options: { shard: { type: 'string' }, testNamePattern: { type: 'string', short: 't' } },
})
const shard = values.shard === undefined ? [] : ['--shard', values.shard]
const pattern = values.testNamePattern === undefined ? [] : ['--testNamePattern', values.testNamePattern]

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

function engineCoverage(totals: Record<string, number>) {
  const engineMode = process.env.SDK_TEST_RUN_ENGINE
  if (!engineMode) return
  const legacy = Object.entries(totals).filter(([key]) => key.startsWith('legacy:'))
    .sort(([first, countA], [second, countB]) => countB - countA || first.localeCompare(second))
  const totalLegacy = legacy.reduce((count, [, entries]) => count + entries, 0)
  printCoverage(totals, totalLegacy)
  if (engineMode === 'coverage' || engineMode === 'only') {
    for (const [key, count] of legacy) console.log(`  ${count}	${key.slice('legacy:'.length)}`)

    if (process.env.SDK_TEST_RUN_ENGINE_FILE_COUNTS === '1') {
      const files = Object.entries(totals).filter(([key]) => key.startsWith('legacy-file:'))
        .sort(([first, countA], [second, countB]) => countB - countA || first.localeCompare(second))
      for (const [key, count] of files) console.log(`  legacy-file\t${count}\t${key.slice('legacy-file:'.length)}`)
    }
    if (engineMode === 'only' && legacy.length !== 0) process.exitCode = 1
  }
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
    '--config', resolve(workspace, 'scripts/vitest-rust.config.mts'), ...filters, ...pattern, ...shard,
  ], {
    cwd: workspace,
    stdio: 'inherit',
    env: {
      ...process.env,
      NODE_OPTIONS: [
        process.env.NODE_OPTIONS,
        '--import=' + new URL('./rust-build/subprocess-runtime.mjs', import.meta.url).href,
      ].filter(Boolean).join(' '),
      SDK_TEST_RUST_BACKEND: backend, SDK_TEST_RUST_ADDON: addon, SDK_TEST_RUST_DISPATCH: observations,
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
  engineCoverage(totals)
  if (process.exitCode === 0 && filters.length === 0 && pattern.length === 0) {
    if (values.shard === undefined) requireDispatch(backend, totals)
    else saveDispatch(backend, values.shard, totals)
  }
} finally {
  rmSync(temp, { recursive: true, force: true })
}

function printCoverage(totals: Record<string, number>, totalLegacy: number) {
  const summary = [
    `owned sessions=${totals['owned-agent-session'] ?? 0}`,
    `owned teams=${totals['owned-team-session'] ?? 0}`,
    `owned direct turns=${totals['owned-direct-turn'] ?? 0}`,
    `legacy session runs=${totals['legacy-agent-run'] ?? 0}`,
    `legacy entries=${totalLegacy}`,
  ]
  console.log('Run engine coverage: ' + summary.join(', '))
}
