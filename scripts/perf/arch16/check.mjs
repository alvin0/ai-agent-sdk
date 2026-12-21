// Correctness only. No clocks, memory probes, GC or throughput runs.
import expected from './outputs.json' with { type: 'json' }
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { fileURLToPath } from 'node:url'
import { canonicalJson, engineFor, engineStarts, loadSdk, stableOutput } from '../p1-agent-ab.mts'
import { lanes } from './common.mjs'
import { plans } from './p1.mjs'

const lane = process.argv[2]
if (lane) {
  assert(lanes.includes(lane))
  globalThis.fetch = () => { throw new Error('Network disabled') }
  const sdk = await loadSdk(lane)
  const results = {}
  for (const [name, { create }] of Object.entries(plans)) {
    const job = create(sdk)
    const engine = engineFor(name)
    const before = engineStarts[engine]
    const output = await job.measure()
    job.check(output)
    if (engine && lane !== 'typescript') assert.equal(engineStarts[engine] - before, 1)
    results[name] = createHash('sha256').update(canonicalJson(stableOutput(name, output))).digest('hex')
    if (name.startsWith('program-')) assert.equal(results[name], results['program-4'])
  }
  console.log(JSON.stringify(results))
} else {
  const [ts, native, wasm] = lanes.map(b => {
    const result = spawnSync(process.execPath, [fileURLToPath(import.meta.url), b], { encoding: 'utf8' })
    assert.equal(result.status, 0, result.stderr)
    return JSON.parse(result.stdout)
  })
  assert.deepEqual(ts, expected)
  assert.deepEqual(native, ts)
  assert.deepEqual(wasm, ts)
  console.log('All three lanes match', ts)
}
