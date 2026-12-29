// One fresh worker per subject and workload. The Rust SDK has no Node.js target.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { availableParallelism, cpus, loadavg, release, totalmem } from 'node:os'
import { resolve } from 'node:path'
import { activity, validity } from './metrics.mjs'
import { binarySizes, installation } from './sdk.mjs'
import { settled, settings, stats } from './steady.mjs'

const jobs = ['simple', 'one-tool', 'stream-reader', 'create-session', 'runtime-http',
  'start-runtime', 'steps-3x4', 'team-2']

function build(root, profile) {
  assert(['dev', 'fast', 'bench'].includes(profile))
  const config = profile === 'fast' ? [
    '--config', 'profile.fast.inherits="dev"', '--config', 'profile.fast.opt-level=2',
    '--config', 'profile.fast.debug=0',
  ] : []
  const args = ['build', '--locked', '--offline', '--bench', 'product',
    '--manifest-path', 'rust/consumer/Cargo.toml', '--target-dir', 'target/dev60',
    '--profile', profile, '--message-format=json-render-diagnostics', ...config]
  const options = { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 }
  const lines = execFileSync('cargo', args, { ...options, stdio: ['ignore', 'pipe', 'inherit'] })
  const artifact = lines.trim().split('\n').map(line => JSON.parse(line))
    .find(event => event.target?.name === 'product' && event.executable)
  assert(artifact, 'Cargo did not build the consumer benchmark')
  const sha256 = createHash('sha256').update(readFileSync(artifact.executable)).digest('hex')
  return {
    profile, command: ['cargo', ...args], executable: artifact.executable, sha256, compilerOptions: artifact.profile,
    runtime: 'Tokio current thread, loopback for runtime-http, stats_alloc/System',
  }
}

function rustRow(env, name) {
  const command = [env.rust.executable, name, ...env.plan.short ? ['--short'] : []]
  const start = activity()
  const text = execFileSync(command[0], command.slice(1), { encoding: 'utf8', cwd: env.cwd })
  const end = activity()
  const data = JSON.parse(text)
  env.rust.compiler ??= data.rustc
  assert.match(data.rustc, /^rustc /)
  assert.equal(data.rustc, env.rust.compiler)
  assert.equal(data.workload, name)
  end.processMs += data.processMs
  return { ...data, start, end, command }
}

function measure(config, name, subject) {
  const { child, env, paths } = config
  if (subject === 'rust') return rustRow(env, name)
  const backend = subject === 'wasm' ? 'wasm' : 'native'
  const side = subject === '0.1.19' ? 'baseline' : 'candidate'
  return child({ ...paths, backend, name, steadyPlan: env.plan }, 'steady', side, 0)
}

async function system(options, revision) {
  const { candidate, baseline, profile, short, subjects } = options
  const env = {
    date: new Date().toISOString(), command: [process.execPath, ...process.execArgv, ...process.argv.slice(1)],
    cwd: process.cwd(), platform: process.platform, release: release(), arch: process.arch,
    cpu: cpus()[0].model, cores: cpus().length, available: availableParallelism(), memoryBytes: totalmem(),
    node: process.version, runner: revision(import.meta.dirname), workspace: revision(candidate),
    plan: settings(short), subjects,
  }
  if (subjects.includes('rust')) env.rust = build(candidate, profile)
  if (subjects.includes('0.1.19')) {
    assert(options.native && options.wasm, 'Supply --native-profile=... and --wasm-profile=... for the two bindings')
    env.baseline = installation(baseline, true)
    env.candidate = installation(candidate, false)
    env.sizes = await binarySizes(env.candidate)
    env.transport = { javascript: 'simulated fetch', rust: 'TCP loopback with a peer in the same process' }
    env.bindings = { native: options.native, wasm: options.wasm, baseline: 'published' }
  }
  return env
}

function options([mode, oldDir, newDir, output, ...args]) {
  assert(output, 'Expected subjects|rust BASELINE WORKSPACE OUTPUT.json [--short] [workloads...]')
  const short = args.includes('--short')
  const setting = (key, fallback) => args.find(value => value.startsWith(key + '='))?.slice(key.length + 1) ?? fallback
  const selected = args.filter(value => !value.startsWith('--'))
  for (const name of selected) assert(jobs.includes(name), 'Unknown workload ' + name)
  const subjects = mode === 'rust' ? ['rust'] : ['0.1.19', 'native', 'wasm', 'rust']
  return { baseline: resolve(oldDir), candidate: resolve(newDir), output, short, subjects,
    profile: setting('--profile', 'fast'), native: setting('--native-profile'),
    wasm: setting('--wasm-profile'), names: selected.length ? selected : jobs }
}

function validate(data, plan) {
  assert.equal(data.samples.length, plan.rounds)
  assert(data.peakKiB > 0, 'A fresh-process peak RSS reading is required')
  const stable = data.warmup.elapsedMs >= plan.minMs && settled(data.warmup.windows)
  assert.equal(data.warmup.stable, stable)
  return stats(data.samples)
}

/** Run the same warmed subjects in fresh processes and retain every measurement. */
export async function runSubjects(argv, child, revision) {
  const input = options(argv)
  const env = await system(input, revision)
  const paths = { candidate: input.candidate, baseline: input.baseline }
  const report = { env, valid: false, rows: [] }
  const save = () => writeFileSync(input.output, JSON.stringify(report, null, 2) + '\n')
  env.loadBefore = loadavg()
  const begin = performance.now()
  save()
  for (const name of input.names) {
    let digest
    for (const subject of input.subjects) {
      const data = measure({ child, env, paths }, name, subject)
      if (subject !== 'rust') {
        digest ??= data.outputSha256
        assert.equal(data.outputSha256, digest, name + ' output drift in ' + subject)
      }
      const summary = validate(data, env.plan)
      report.rows.push({ name, subject, summary, ...data })
      save()
    }
  }
  env.loadAfter = loadavg()
  env.durationMs = performance.now() - begin
  const rows = report.rows.map(row => ({ blocks: [row], samples: row.samples }))
  const host = validity(env.loadBefore, env.loadAfter, rows)
  const stable = report.rows.every(row => row.warmup.stable)
  Object.assign(report, { host, stable, diagnostic: input.short, valid: stable && host.valid })
  save()
  printReport(report, input)
}

function printReport(report, input) {
  if (!report.valid) {
    const { host, stable } = report
    console.error('Invalid run', input.output, { host, stable })
    process.exitCode = 2
    return
  }
  console.log('workload subject samples CPUms ops/s p50ms p95ms peakKiB')
  for (const { name, subject, summary, peakKiB } of report.rows) {
    const { count, cpuMs, opsPerSecond, p50Ms, p95Ms } = summary
    console.log(name, subject, count, ...[cpuMs, opsPerSecond, p50Ms, p95Ms].map(v => v.toFixed(4)), peakKiB)
  }
  console.log(input.short ? 'Valid short diagnostic' : 'Valid run', input.output)
}
