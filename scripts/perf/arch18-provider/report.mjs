import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const dir = process.argv[2]
const lanes = ['ts', 'native', 'wasm']
const rounds = Array.from({ length: 10 }, (_, i) => i)
const read = (round, lane, group) => {
  const file = resolve(dir, [round, lane, group].join('-') + '.json')
  const row = JSON.parse(readFileSync(file, 'utf8'))
  assert.deepEqual([row.mode, row.lane, row.group], [String(round), lane, group])
  return row
}
function median(items) {
  const sorted = [...items].sort((a, b) => a - b)
  assert(sorted.length && sorted.every(Number.isFinite))
  return (sorted[Math.floor(sorted.length / 2)] + sorted[Math.floor((sorted.length - 1) / 2)]) / 2
}
function format(x) { return x.toFixed(3) }
function ratio(sample, control) {
  const values = sample.map((v, i) => control[i] / v)
  let state = 180019
  const pick = () => {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0
    return values[Math.floor(values.length * state / 2 ** 32)]
  }
  const sorted = Array.from({ length: 10000 }, () => median(values.map(pick))).sort((a, b) => a - b)
  return format(median(values)) + ' [' + format(sorted[499]) + ', ' + format(sorted[9499]) + ']'
}
function table(columns, rows) {
  console.log('| ' + columns.join(' | ') + ' |')
  console.log('|' + columns.map(() => '---').join('|') + '|')
  for (const row of rows) console.log('| ' + row.join(' | ') + ' |')
  console.log()
}
const controls = []
const results = []
for (const group of ['provider', 'mcp']) {
  const checks = lanes.map(lane => read('check', lane, group))
  const runs = process.argv[3] === '--check' ? [] : rounds.map(round => lanes.map(lane => read(round, lane, group)))
  for (const batch of [checks, ...runs]) assert.equal(new Set(batch.map(x => x.digest)).size, 1)
  for (const { name } of checks[0].rows) {
    const label = name.replace('mcp-catalog-calls-cold/', 'MCP cold ').replace('mcp-catalog-calls/', 'MCP warm ')
    const [ts, native, wasm] = checks.map(check => check.rows.find(row => row.name === name))
    for (const row of [native, wasm]) {
      assert.equal(row.dispatches, ts.dispatches)
      assert.equal(row.encodes, ts.encodes)
      assert.equal(row.admissions, native.admissions)
    }
    controls.push([label, ts.encodes, ts.dispatches, native.admissions, native.entries, wasm.entries])
    if (!runs.length) continue
    for (const metric of ['wall', 'cpu']) {
      const [ref, n, w] = lanes.map((_, index) => runs.map(batch => {
        const samples = batch[index].rows.filter(row => row.name === name)
        assert.equal(samples.length, group === 'mcp' ? 15 : 1)
        return median(samples.map(sample => sample[metric]))
      }))
      results.push([label, metric, ...[ref, n, w].map(list => format(median(list))), ratio(n, ref), ratio(w, ref)])
    }
  }
}
table(['Case', 'Encodes', 'Model sends', 'Admissions per Rust lane', 'Native entries', 'WASM entries'], controls)
if (results.length) table(['Case', 'Clock', 'TS ms', 'Native ms', 'WASM ms', 'TS/native [90% CI]', 'TS/WASM [90% CI]'], results)
