import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { availableParallelism, cpus, loadavg } from 'node:os'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { agents } from './agents.mjs'
import { runtime } from './runtime.mjs'
import { binarySizes, installation } from './sdk.mjs'
import { allocations, compare, plan, quiet, schedule, summary, validity } from './metrics.mjs'
import targets from './targets.json' with { type: 'json' }

const workloads = ['cold-start', ...Object.keys({ ...agents, ...runtime })]
const worker = fileURLToPath(new URL('./worker.mjs', import.meta.url))

function child(options, probe, side, block) {
  const args = []
  if (options.backend === 'wasm') args.push('--no-addons')
  if (probe === 'memory') args.push('--expose-gc')
  args.push(worker, JSON.stringify({ ...options, probe, side, block }))
  if (options.name === 'cold-start') args.push(String(process.hrtime.bigint()))
  const result = spawnSync(process.execPath, args, {
    stdio: ['ignore', 'pipe', 'inherit', 'pipe'], encoding: 'utf8', maxBuffer: 32 * 1024 * 1024,
  })
  if (result.error) throw result.error
  assert.equal(result.status, 0, options.name + ' ' + probe + ' failed ' + (result.signal ?? result.status))
  const data = JSON.parse(result.output[3])
  if (probe === 'memory') {
    Object.assign(data, allocations(result.stdout, options.name === 'cold-start' ? 1 : plan.memoryRuns))
  }
  return data
}

function measure(options) {
  const { name, backend } = options
  const blocks = []
  const samples = []
  let outputSha256
  function checked(probe, side, block) {
    const data = child(options, probe, side, block)
    outputSha256 ??= data.outputSha256
    assert.equal(data.outputSha256, outputSha256, [name, side, probe, block, 'output mismatch'].join(' '))
    return data
  }
  for (const { block, side } of schedule(name === 'cold-start')) {
    const data = checked('timing', side, block)
    blocks.push({ block, side, start: data.start, end: data.end, outputSha256: data.outputSha256 })
    samples.push(...data.samples)
  }
  const memory = {}
  const stats = {}
  for (const side of ['baseline', 'candidate']) {
    memory[side] = checked('memory', side)
    stats[side] = summary(samples, side, memory[side])
  }
  const crossings = backend === 'wasm' ? checked('crossings', 'candidate') : null
  const comparison = compare(name, backend, stats.baseline, stats.candidate)
  return { name, blocks, samples, outputSha256, memory, stats, crossings, ...comparison }
}

function printRow(row) {
  const fixed = value => value.toFixed(3)
  const range = metric => [metric.minMean, metric.maxMean].map(fixed).join('..')
  for (const [side, stats] of Object.entries(row.stats)) {
    const { cpuMs, elapsedMs, mockMs, opsPerSecond, v8AllocatedBytes, peakRssBytes } = stats
    const times = [cpuMs.mean, elapsedMs.mean, mockMs.mean, elapsedMs.p50, elapsedMs.p95, elapsedMs.p99]
    console.log(row.name, side, ...times.map(fixed), fixed(opsPerSecond), range(cpuMs), range(elapsedMs),
      Math.round(v8AllocatedBytes), stats.rssAfterImportBytes, stats.rssGrowthBytes, peakRssBytes,
      stats.wasmMemoryBytes ?? '-')
  }
  const { toJs, toRust, toRustWithoutGlue } = row.crossings ?? {}
  if (row.crossings) console.log('WASM calls', { toJs, toRust, toRustWithoutGlue })
  const ratios = Object.entries(row.ratios).map(([key, value]) => key + '=' + fixed(value))
  const proposed = Object.entries(row.proposed).map(([key, { met, source }]) =>
    key + '(' + source + ')=' + (met ? 'met' : 'miss'))
  console.log('Ratios', ...ratios)
  if (proposed.length) console.log(targets.state, ...proposed)
}

function revision(cwd) {
  const git = args => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  try {
    const commit = git(['rev-parse', 'HEAD'])
    const roots = [':(top)packages', ':(top)rust', ':(top)scripts', ':(top,exclude)packages/*/dist-*']
    const changed = git(['--no-optional-locks', 'status', '--porcelain', '--', ...roots]).length > 0
    return { commit, changed }
  } catch {
    return { commit: null }
  }
}

async function environment(options) {
  const { backend, baseline, candidate } = options
  const workspace = installation(candidate, false)
  const sizes = await binarySizes(workspace)
  return {
    date: new Date().toISOString(), node: process.version, platform: process.platform, arch: process.arch,
    cpu: cpus()[0].model, cores: cpus().length, available: availableParallelism(),
    runner: revision(import.meta.dirname), workspace: revision(candidate),
    backend, baseline: installation(baseline, true), candidate: workspace, sizes,
    plan, targets, quiet, loadBefore: loadavg(),
  }
}

async function main() {
  const [backend, oldDir, newDir, output, ...filter] = process.argv.slice(2)
  assert(['native', 'wasm'].includes(backend) && output,
    'Usage: node scripts/perf/product/run.mjs native|wasm BASELINE WORKSPACE OUTPUT.json [workload ...]')
  const selection = filter.length ? filter : workloads
  for (const name of selection) assert(workloads.includes(name), 'Unknown workload ' + name)
  const options = { backend, baseline: resolve(oldDir), candidate: resolve(newDir) }
  const env = await environment(options)
  const rows = []
  const report = { env, valid: false, rows }
  writeFileSync(output, JSON.stringify(report) + '\n')
  console.log(JSON.stringify(env, null, 2))
  console.log('workload side CPUms elapsedMs mockMs p50ms p95ms p99ms ops/s CPUrange wallRange',
    'v8AllocatedBytes rssAfterImportBytes rssGrowthBytes peakRssBytes wasmMemoryBytes')
  for (const name of selection) {
    const row = measure({ ...options, name })
    rows.push(row)
    printRow(row)
    writeFileSync(output, JSON.stringify(report) + '\n')
  }
  env.loadAfter = loadavg()
  Object.assign(report, validity(env.loadBefore, env.loadAfter, rows))
  writeFileSync(output, JSON.stringify(report, null, 2) + '\n')
  console.log('Load after', env.loadAfter, 'peak 1m', report.maxLoad1, 'other cores', report.otherCores)
  if (report.valid) console.log('Valid run.', output)
  else {
    console.error('INVALID run. Host quietness check failed. Raw samples saved in', output)
    process.exitCode = 2
  }
}

await main()
