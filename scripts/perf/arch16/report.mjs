// Rebuild the tables from raw JSON. No SDK or timing run is started here.
import expected from './outputs.json' with { type: 'json' }
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { workspace } from '../../rust-build/common.mts'
import { plans } from './p1.mjs'
import { lanes, median, MiB } from './common.mjs'

const read = (group, id) => JSON.parse(readFileSync(resolve(workspace, 'target/arch16', group, id + '.json')))
const values = (group, task, lane, n, count = 0) =>
  Array.from({ length: n }, (_, i) => read(group, [task, lane, i, count].join('.')))
const fmt = (x, decimals = 2) => x == null ? '—' : x.toFixed(decimals)
const print = (...cells) => console.log('| ' + cells.join(' | ') + ' |')
function header(title, label = 'Workload') {
  console.log('\n### ' + title + '\n')
  print(label, 'TS', 'Native', 'WASM', 'Native ×', 'WASM ×')
  print('---', '---:', '---:', '---:', '---:', '---:')
}
function row(name, xs, higher = false, decimals = 2) {
  const ratios = xs.slice(1).map(x => {
    if (!(x > 0 && xs[0] > 0)) return '—'
    const ratio = higher ? x / xs[0] : xs[0] / x
    return fmt(ratio, ratio < 0.01 ? 4 : 2)
  })
  print(name, ...xs.map(x => fmt(x, decimals)), ...ratios)
}

function p1() {
  const names = Object.keys(plans)
  const trials = name => lanes.map(b => values('p1', name, b, 3))
  const program = read('p1', 'program-4.typescript.0.0').digest
  for (const name of names) {
    const records = trials(name).flat()
    assert(records.every(x => x.digest === expected[name]), name + " output drift")
    if (name.startsWith('program-')) assert.equal(records[0].digest, program)
    for (const b of lanes) {
      assert.equal(read('alloc', name + '.' + b + '.0.-1').digest, records[0].digest)
      for (const count of b === 'native' ? [2, 6] : b === 'wasm' ? [6] : []) {
        assert.equal(read('count', name + '.' + b + '.0.' + count).digest, records[0].digest)
      }
    }
  }
  for (const [key, label] of [['ms', 'Wall ms/op'], ['cpu', 'Main-thread CPU µs/op']]) {
    header(label)
    for (const name of names) {
      const byLane = trials(name).map(reps => reps.map(r => median(r.samples.map(x => x[key]))))
      const spans = byLane.map(reps => [median(reps), Math.min(...reps), Math.max(...reps)].map(x => fmt(x, key === 'ms' ? 3 : 1)))
      print(name, ...spans.map(([m, lo, hi]) => m + ' [' + lo + ', ' + hi + ']'),
        ...byLane.slice(1).map(reps => fmt(median(reps.map((x, i) => byLane[0][i] / x)))))
    }
  }
  header('V8 allocated KiB/op')
  for (const name of names) row(name, lanes.map(b => read('alloc', name + '.' + b + '.0.-1').bytes / 1024))
  console.log('\n### V8 used-heap delta and boundary counts per op\n')
  print('Workload', 'TS KiB', 'Native KiB', 'WASM KiB', 'N-API', 'WASM imports')
  print('---', '---:', '---:', '---:', '---:', '---:')
  for (const name of names) {
    const get = n => read('count', name + '.native.0.' + n).napi
    const napi = (get(6) - get(2)) / 4
    assert(napi >= 0)
    print(name, ...trials(name).map(reps => fmt(median(reps.map(r => median(r.samples.map(x => x.netHeap)))) / 1024)),
      napi, fmt(read('count', name + '.wasm.0.6').imports, 1))
  }
  for (const keys of [['rss', 'heapUsed', 'heapTotal'], ['external', 'arrayBuffers', 'linear']]) {
    console.log('\n### ' + keys.join(' / ') + ' in MiB, warm → end\n')
    print('Workload', 'TS', 'Native', 'WASM', 'Native ' + keys[0] + ' ×', 'WASM ' + keys[0] + ' ×')
    print('---', '---:', '---:', '---:', '---:', '---:')
    for (const name of names) {
      const cells = trials(name).map(reps => keys.map(key =>
        ['warm', 'end'].map(p => reps[0][p][key] === null ? null : median(reps.map(r => r[p][key])) / MiB)))
      print(name, ...cells.map(c => c.map(([a, b]) => a === null ? '—' : fmt(a) + '→' + fmt(b)).join(' / ')),
        ...cells.slice(1).map(c => fmt(cells[0][0][1] / c[0][1])))
    }
  }
}

function stress() {
  header('Session startup in ms', 'Phase')
  for (const key of ['importMs', 'firstMs', 'coldMs', 'secondMs']) {
    row(key, lanes.map(b => median(values('cold', 'cold', b, 5).map(x => x[key]))))
  }
  header('P0 concurrency, capacity and large stream', 'Metric')
  const stat = (name, f) => lanes.map(b => median(values('stress', name, b, 3).map(f)))
  row('100 agents, turns/s', stat('concurrent', x => x.perSecond), true)
  for (const k of ['p50', 'p99']) row('Latency ' + k + ' ms', stat('concurrent', x => x[k]))
  for (const k of ['rss', 'heapUsed', 'external', 'arrayBuffers', 'linear']) {
    const pts = stat('active', x => (x.held[k] - x.base[k]) / 1024000)
    row('1,000 held, ' + k + ' KiB/session', k === 'linear' ? [null, null, pts[2]] : pts)
  }
  row('20 MiB SSE ms', stat('large', x => x.ms))
  row('Process peak RSS MiB', stat('large', x => x.maxRssKiB / 1024))
  for (const k of ['heapUsed', 'external', 'linear']) {
    const pts = stat('large', x => x.peak[k] / MiB)
    row('Sampled peak ' + k + ' MiB', k === 'linear' ? [null, null, pts[2]] : pts)
  }
  console.log('\n### Cancellation\n')
  print('Lane', 'Aborts', 'Settlements', 'Extra handles', 'Timeouts', 'Active resources before → after')
  print('---', '---:', '---:', '---:', '---:', '---:')
  for (const b of lanes) {
    const x = read('stress', 'cancel.' + b + '.0.0')
    print(b, x.exited, x.settled, x.extraHandles.length, x.outstanding, x.before.length + ' → ' + x.after.length)
  }
  header('P1 larger workloads in ms', 'Metric')
  row('1,000 tool calls', stat('tools', x => x.ms))
  for (const k of ['append', 'project', 'compact']) row('10,000 messages, ' + k, stat('history', x => x[k]))
  const remaining = lanes.flatMap(b => values('stress', 'history', b, 3).map(x => x.remaining))
  assert(remaining.every(n => n === remaining[0]))
  console.log('\nCompaction left ' + remaining[0] + ' visible messages in every lane.')
}

function smoke() {
  const data = read('smoke', 'samples')
  const ms = read('smoke', 'elapsed').ms
  assert(ms >= 3600000)
  console.log('\n### Smoke after ' + fmt(ms / 1000) + ' seconds\n')
  print('Lane', 'Turns', 'Heap MiB', 'RSS MiB', 'Linear MiB', 'Heap slope', 'RSS slope', 'Linear slope')
  print('---', '---:', '---:', '---:', '---:', '---:', '---:', '---:')
  for (const b of lanes) {
    const series = data[b].filter(x => x.memory && x.turns >= 10000)
    assert.equal(series.length, 91)
    assert.equal(series.at(-1).turns, 100000)
    const keys = ['heapUsed', 'rss', 'linear']
    const delta = k => [series[0], series.at(-1)].map(x => fmt(x.memory[k] / MiB)).join('→')
    const slope = k => {
      const dx = series.map(x => (x.turns - 55000) / 1000)
      return fmt(series.reduce((s, x, i) => s + dx[i] * x.memory[k], 0) / dx.reduce((s, d) => s + d * d, 0) / 1024)
    }
    const project = f => keys.map(k => series[0].memory[k] === null ? '—' : f(k))
    print(b, series.at(-1).turns, ...project(delta), ...project(slope))
  }
  header('Active time per completed smoke turn, ms', 'Metric')
  row('Active batch time / turns', lanes.map(b => data[b].slice(1).reduce((s, x) => s + x.ms, 0) / 100000), false, 3)
}

for (const group of ['cold', 'p1', 'stress', 'alloc', 'count', 'smoke']) {
  assert.equal(read(group, 'metadata').head, read('p1', 'metadata').head)
}
p1()
stress()
smoke()
