// node scripts/perf/arch18-provider/run.mjs check|time RESULTS QUIET_DIR
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const [mode, directory, scratch] = process.argv.slice(2)
assert(directory && (mode === 'check' || (mode === 'time' && scratch)))
mkdirSync(directory, { recursive: true })
const lanes = ['ts', 'native', 'wasm']
const groups = ['provider', 'mcp']
const child = fileURLToPath(new URL('child.mjs', import.meta.url))
const path = (round, lane, group) => resolve(directory, [round, lane, group].join('-') + '.json')
function one(round, lane, group) {
  const out = path(round, lane, group)
  const proc = spawnSync(process.execPath, ['--experimental-transform-types', child, lane, group, String(round), out],
    { stdio: 'inherit' })
  assert.equal(proc.status, 0, [round, lane, group, proc.signal].join(' '))
}
function compare(round, group) {
  const [ref, ...subjects] = lanes.map(lane => {
    const result = JSON.parse(readFileSync(path(round, lane, group), 'utf8'))
    assert.deepEqual([result.lane, result.group, result.mode], [lane, group, String(round)])
    return result
  })
  for (const subject of subjects) {
    assert.equal(subject.digest, ref.digest)
    assert.deepEqual(subject.rows.map(row => row.name), ref.rows.map(row => row.name))
    if (round === 'check') {
      for (const [i, row] of subject.rows.entries()) {
        assert(row.entries > 0)
        assert.equal(row.encodes, ref.rows[i].encodes)
        assert.equal(row.dispatches, ref.rows[i].dispatches)
        // Rust captures the exchange once for each generation. A retry reuses that capture.
        if (row.name === 'P23') assert.deepEqual([row.encodes, row.dispatches, row.admissions], [201, 416, 201])
      }
    }
  }
}
for (const group of groups) {
  if (mode === 'check') for (const lane of lanes) one('check', lane, group)
  compare('check', group)
}
if (mode === 'time') {
  const request = resolve(scratch, 'quiet-request')
  const grant = resolve(scratch, 'quiet-granted')
  const owns = () => existsSync(request) && readFileSync(request, 'utf8').trim() === 'perf-wire'
  const release = () => { if (owns()) unlinkSync(request) }
  const orders = ['012', '210', '102', '201', '120', '021', '102', '201', '021', '120']
  while (true) {
    if (!existsSync(grant)) {
      try {
        writeFileSync(request, 'perf-wire\n', { flag: 'wx' })
        break
      } catch (error) { if (error.code !== 'EEXIST') throw error }
    }
    await sleep(2000)
  }
  process.on('exit', release)
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(signal, () => process.exit(1))
  console.log('Requested quiet window')
  while (!existsSync(grant)) {
    assert(owns())
    await sleep(2000)
  }
  console.log('Granted')
  for (const [round, order] of orders.entries()) {
    for (const group of groups) {
      for (const index of order) {
        assert(owns() && existsSync(grant), 'Quiet window ended')
        one(round, lanes[index], group)
        assert(owns() && existsSync(grant), 'Quiet window ended')
      }
      compare(round, group)
      console.log(round, group, 'passed')
    }
  }
}
