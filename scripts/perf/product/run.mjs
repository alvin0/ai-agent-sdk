import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { availableParallelism, cpus, loadavg } from 'node:os'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { agents } from './agents.mjs'
import { runtime } from './runtime.mjs'
import { binarySizes, installation } from './sdk.mjs'
import { allocations, compare, compareMemory, plan, quiet, schedule, summary, validity } from './metrics.mjs'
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

// Space out the most CPU-intensive WASM workers. Include the gap in the load
// check and the total suite duration, outside all worker and operation timers.
async function gapLoads(name, backend) {
  const loads = []
  if (backend === 'wasm' && name === 'agents-100') {
    for (let i = 0; i < plan.wasmAgents100GapSeconds; i++) {
      await delay(1000)
      loads.push(loadavg()[0])
    }
  }
  return loads
}

async function measureProfile({ name, backend }, profile, checked) {
  const blocks = []
  const samples = []
  for (const { block, side } of schedule(profile === 'cold')) {
    const { samples: batch, ...data } = checked('timing', side, block, profile)
    blocks.push({ block, side, ...data, gapLoads: await gapLoads(name, backend) })
    samples.push(...batch)
  }
  const baseline = summary(samples, 'baseline', blocks)
  const candidate = summary(samples, 'candidate', blocks)
  const comparison = compare(name, backend, baseline, candidate)
  return { blocks, samples, stats: { baseline, candidate }, ...comparison }
}

async function measure(options) {
  const { name, backend } = options
  let outputSha256
  function checked(probe, side, block, profile) {
    const data = child({ ...options, profile }, probe, side, block)
    outputSha256 ??= data.outputSha256
    const label = [name, profile, side, probe, block, 'output mismatch'].join(' ')
    assert.equal(data.outputSha256, outputSha256, label)
    return data
  }
  const profiles = {}
  const names = name === 'cold-start' ? ['cold'] : Object.keys(plan.minWarmupMs)
  for (const profile of names) profiles[profile] = await measureProfile(options, profile, checked)
  const memory = { baseline: checked('memory', 'baseline'), candidate: checked('memory', 'candidate') }
  const crossings = backend === 'wasm' ? checked('crossings', 'candidate') : null
  return { name, profiles, outputSha256, memory, memoryRatios: compareMemory(backend, memory), crossings }
}

const fixed = value => value.toFixed(3)

function printTargets(profile, proposed) {
  const checks = Object.entries(proposed).map(([key, { met, source }]) =>
    key + '(' + source + ')=' + (met ? 'met' : 'miss'))
  if (checks.length) console.log(targets.state, profile, ...checks)
}

function printProfile(name, profile, { stats, blocks, proposed }) {
  const range = metric => [metric.minMean, metric.maxMean].map(fixed).join('..')
  for (const [side, data] of Object.entries(stats)) {
    const { cpuMs, elapsedMs, mockMs, opsPerSecond, anonBytes, fileBytes } = data
    const times = [cpuMs.mean, elapsedMs.mean, mockMs.mean, elapsedMs.p50, elapsedMs.p95, elapsedMs.p99]
    const warmups = blocks.filter(b => b.side === side).map(b => b.warmup?.operations ?? 0)
    console.log(name, profile, side, ...times.map(fixed), fixed(opsPerSecond), range(cpuMs), range(elapsedMs),
      anonBytes?.mean ?? '-', fileBytes?.mean ?? '-', warmups.join('/'))
  }
  printTargets(profile, proposed)
}

function printRow({ name, profiles, memory, memoryRatios, crossings }) {
  const comparisons = []
  for (const [profile, data] of Object.entries(profiles)) {
    printProfile(name, profile, data)
    const ratios = Object.entries(data.ratios).map(([key, { mean, min, max }]) =>
      key + '=' + fixed(mean) + ' [' + fixed(min) + '..' + fixed(max) + ']')
    comparisons.push(profile + ' ' + ratios.join(' '))
  }
  console.log('Ratios', name, comparisons.join(' | '))
  for (const [side, data] of Object.entries(memory)) {
    const { v8AllocatedBytes, rssGrowthBytes, peakRssBytes, wasmMemoryBytes, imported, finished } = data
    console.log('Memory', name, side, { v8AllocatedBytes, rssGrowthBytes, peakRssBytes, wasmMemoryBytes,
      imported, finished })
  }
  console.log('Memory ratios', 'v8Allocated=' + fixed(memoryRatios.v8Allocated),
    'peakRss=' + fixed(memoryRatios.peakRss))
  printTargets('memory', memoryRatios.proposed)
  if (crossings) {
    const { toJs, toRust, toRustWithoutGlue } = crossings
    console.log('WASM calls', { toJs, toRust, toRustWithoutGlue })
  }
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
    command: [process.execPath, ...process.execArgv, ...process.argv.slice(1)], cwd: process.cwd(),
    date: new Date().toISOString(), node: process.version, platform: process.platform, arch: process.arch,
    cpu: cpus()[0].model, cores: cpus().length, available: availableParallelism(),
    runner: revision(import.meta.dirname), workspace: revision(candidate),
    backend, baseline: installation(baseline, true), candidate: workspace, sizes,
    plan, targets, quiet, loadBefore: loadavg(),
  }
}

async function main() {
  const [backend, oldDir, newDir, output, ...filter] = process.argv.slice(2)
  if (backend === 'subjects' || backend === 'rust') {
    const { runSubjects } = await import('./subjects.mjs')
    return runSubjects(process.argv.slice(2), child, revision)
  }
  assert(['native', 'wasm'].includes(backend) && output,
    'Usage: node scripts/perf/product/run.mjs native|wasm BASELINE WORKSPACE OUTPUT.json [workload ...]')
  const selection = filter.length ? filter : workloads
  for (const name of selection) assert(workloads.includes(name), 'Unknown workload ' + name)
  const options = { backend, baseline: resolve(oldDir), candidate: resolve(newDir) }
  const start = performance.now()
  const env = await environment(options)
  const rows = []
  const report = { env, valid: false, rows }
  writeFileSync(output, JSON.stringify(report) + '\n')
  console.log(JSON.stringify(env, null, 2))
  console.log('workload profile side CPUms elapsedMs mockMs p50ms p95ms p99ms ops/s CPUrange wallRange',
    'endAnonBytes endFileBytes warmupOperations')
  for (const name of selection) {
    const row = await measure({ ...options, name })
    rows.push(row)
    printRow(row)
    writeFileSync(output, JSON.stringify(report) + '\n')
  }
  env.loadAfter = loadavg()
  env.durationMs = performance.now() - start
  const profiles = rows.flatMap(row => Object.values(row.profiles))
  Object.assign(report, validity(env.loadBefore, env.loadAfter, profiles))
  console.log('Duration seconds', fixed(env.durationMs / 1000))
  writeFileSync(output, JSON.stringify(report, null, 2) + '\n')
  console.log('Load after', env.loadAfter, 'peak 1m', report.maxLoad1, 'other cores', report.otherCores)
  if (report.valid) console.log('Valid run.', output)
  else {
    console.error('INVALID run. Host quietness check failed. Raw samples saved in', output)
    process.exitCode = 2
  }
}

await main()
