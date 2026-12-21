// Run with Node 24. Only this coordinator is an entry point.
import assert from 'node:assert/strict'
import { spawnSync, fork, execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { workspace } from '../../rust-build/common.mts'
import { lanes, now } from './common.mjs'
import { plans } from './p1.mjs'

const [selection, ...filter] = process.argv.slice(2)
const baseline = ['cold', 'p1', 'alloc', 'count', 'stress', 'smoke']
const groups = [...baseline, 'pilot', 'all']
assert(selection !== 'all' || !filter.length)
assert(groups.includes(selection), 'Specify one of ' + groups.join(', '))
const stress = ['concurrent', 'active', 'cancel', 'large', 'tools', 'history']
const directory = group => resolve(workspace, 'target/arch16', group)
const child = fileURLToPath(new URL('child.mjs', import.meta.url))
const quiet = process.env.ARCH16_QUIET_DIR || '/tmp/claude-0/s/208457560084/scratchpad'
const request = resolve(quiet, 'quiet-request')
const grant = resolve(quiet, 'quiet-granted')
const env = { ...process.env, ARCH16_GRANTED: 'yes' }
const metadata = { node: process.version, head: execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim(),
  baseline: '65bdc1d', filter }
const write = (group, key, value) => writeFileSync(resolve(directory(group), key + '.json'), JSON.stringify(value, null, 2) + '\n')

function checkGrant() {
  assert(existsSync(grant) && readFileSync(request, 'utf8').trim() === 'perf-runtime', 'Lost quiet window')
}

function measure(mode, lane, task, name, rep, count = 0) {
  checkGrant()
  const key = [name, lane, rep, count].join('.')
  const destination = resolve(directory(mode), key + '.json')
  const args = [process.execPath, '--expose-gc', child, lane, task, name, String(count), destination]
  if (count > 0 && lane === 'native') args.unshift('napi-count')
  if (count === -1) {
    args.splice(1, 0, '--trace-gc-nvp')
    args.unshift('stdbuf', '-oL')
  }
  if (existsSync(destination)) unlinkSync(destination)
  const run = spawnSync(args[0], args.slice(1), { env, encoding: 'utf8', timeout: 300000, maxBuffer: 64 * 1024 ** 2 })
  if (run.error) throw run.error
  assert(run.status === 0 && existsSync(destination), key + '\n' + run.stderr)
  const result = JSON.parse(readFileSync(destination))
  if (count === -1) {
    const trace = run.stdout.split('ARCH16_BEGIN')[1]?.split('ARCH16_END')[0]
    assert(trace && run.stdout.includes('ARCH16_END'))
    const events = trace.split('\n').filter(line => line.includes(' gc=') && line.includes('pause='))
    assert(events.length > 0, 'Missing GC statistics: ' + trace.slice(0, 300))
    result.allocations = events.map(line => Number(/\ballocated=(\d+)/.exec(line)?.[1]))
    assert(result.allocations.every(Number.isSafeInteger), 'Incomplete GC statistics: ' + trace.slice(0, 600))
    result.bytes = result.allocations.reduce((a, b) => a + b, 0) / result.operations
    write(mode, key, result)
  }
  if (count > 0 && lane === 'native') {
    result.napi = Number(/^TOTAL\s+(\d+)/m.exec(run.stdout)?.[1])
    assert(result.napi > 0, 'Missing napi-count probes')
    write(mode, key, result)
  }
  console.error('checked', key)
  return result
}

function suite(mode) {
  const names = mode === 'stress' ? stress : mode === 'cold' ? ['cold'] : Object.keys(plans)
  assert(filter.every(x => names.includes(x)))
  const reps = { cold: 5, p1: 3, count: 1, alloc: 1, stress: 3 }[mode]
  const digests = new Map()
  for (let rep = 0; rep < reps; rep++) {
    for (const name of filter.length ? filter : names) {
      if (name === 'cancel' && rep > 0) continue
      for (let j = 0; j < 3; j++) {
        const lane = lanes[(j + rep) % 3]
        if (mode === 'count' && lane === 'typescript') continue
        const task = mode === 'stress' ? name : mode === 'cold' ? 'cold' : 'p1'
        const counts = mode === 'alloc' ? [-1] : mode !== 'count' ? [0] : lane === 'native' ? [2, 6] : [6]
        for (const count of counts) {
          const result = measure(mode, lane, task, name, rep, count)
          if (task === 'p1') {
            const id = name.startsWith('program-') ? 'program-4' : name
            if (!digests.has(id)) digests.set(id, result.digest)
            assert.equal(result.digest, digests.get(id), name + ' output mismatch')
          }
        }
      }
    }
  }
}

function receive(worker) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => fail('timeout'), 90000)
    function cleanup() {
      clearTimeout(timer)
      worker.off('exit', fail)
      worker.off('message', done)
    }
    function fail(code) { cleanup(); reject(new Error('Smoke child ended early: ' + code)) }
    function done(msg) { cleanup(); resolve(msg) }
    worker.once('message', done)
    worker.once('exit', fail)
  })
}

async function smoke(mode) {
  // Persistent isolates, one runnable workload at a time. The coordinator alone
  // keeps the time series, so its growth cannot contaminate retained heap.
  const batches = mode === 'pilot' ? 3 : 1000
  const duration = mode === 'pilot' ? 0 : 3600000
  const size = mode === 'pilot' ? 10 : 100
  const workers = {}
  const data = {}
  try {
    for (const lane of lanes) {
      const worker = fork(child, [lane, 'soak'], { execArgv: ['--expose-gc'], env })
      workers[lane] = worker
      data[lane] = [await receive(worker)]
    }
    const begin = now()
    for (let i = 1; i <= batches; i++) {
      checkGrant()
      for (let j = 0; j < 3; j++) {
        const lane = lanes[(i + j) % 3]
        const reply = receive(workers[lane])
        workers[lane].send({ size, sample: i % 10 === 0 || i === batches })
        const row = await reply
        assert.equal(row.turns, i * size)
        data[lane].push({ ...row, elapsed: now() - begin })
      }
      if (i % 50 === 0 || i === batches) {
        console.error(i * size, 'turns/lane')
        write(mode, 'samples', data)
      }
      const delay = begin + duration * i / batches - now()
      if (delay > 0) await sleep(Math.ceil(delay))
    }
    write(mode, 'elapsed', { ms: now() - begin })
  } finally {
    for (const worker of Object.values(workers)) worker.kill()
  }
}

console.error('Waiting for quiet slot', selection)
for (;;) {
  while (existsSync(grant) || existsSync(request)) await sleep(1000)
  try {
    writeFileSync(request, 'perf-runtime\n', { flag: 'wx' })
    break
  } catch (error) {
    if (error.code !== 'EEXIST') throw error
  }
}
let released = false
function release() {
  if (released) return
  released = true
  if (existsSync(request) && readFileSync(request, 'utf8').trim() === 'perf-runtime') unlinkSync(request)
}
process.on('exit', release)
for (const signal of ['SIGTERM', 'SIGINT']) process.once(signal, () => process.exit(1))
console.error('Requested quiet window for', selection)
while (!existsSync(grant)) await sleep(1000)
try {
  for (const mode of selection === 'all' ? baseline : [selection]) {
    checkGrant()
    mkdirSync(directory(mode), { recursive: true })
    write(mode, 'metadata', { ...metadata, mode, started: new Date() })
    if (mode === 'smoke' || mode === 'pilot') await smoke(mode)
    else suite(mode)
    checkGrant()
  }
} finally {
  release()
}
