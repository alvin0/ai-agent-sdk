// Run with scripts/perf/arch17/window.py. Archive the control's core dist,
// sdk.node and sdk-wasm under target/m3/control, as for P1 --host-pair.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mixedRows } from './m3-mixed.mjs'
import { loadSdk } from './p1-agent-ab.mts'

assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('Offline workloads only') }
const [lane, order = '0', control = 'target/m3/control'] = process.argv.slice(2)
assert(['typescript', 'native', 'wasm'].includes(lane))
assert(['0', '1'].includes(order))
const loads = lane === 'typescript' ? [undefined] : order === '1' ? [undefined, control] : [control, undefined]
const sdks = []
for (const root of loads) sdks.push(await loadSdk(lane, undefined, root))
if (order === '1') sdks.reverse()
const mixed = process.argv[5] === 'mixed'
const source = mixed ? mixedRows() : Array.from({ length: 10000 }, (_, i) => ({
  kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
    content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
}))
const samples = sdks.map(() => ({ one: [], many: [] }))
const hash = x => createHash('sha256').update(JSON.stringify(x)).digest('hex')
const expected = hash(source.map((event, i) => ({ seq: i + 1, event, surfaceOp: 'append' })))

// The same public first write as arch17-setup. Prepare fresh histories
// and messages outside each group of 128 calls. Report µs per call.
function one({ core, agent }, sample) {
  const list = Array.from({ length: 128 }, () =>
    [new agent.History(), { kind: 'user', message: core.createTextMessage('Check the rows.') }])
  const out = []
  const start = performance.now()
  for (const [h, event] of list) out.push(h.append(event))
  sample?.one.push((performance.now() - start) * 1000 / list.length)
  for (let i = 0; i < list.length; i++) {
    assert.equal(out[i].seq, 1)
    assert.equal(out[i].surfaceOp, 'append')
    assert.equal(JSON.stringify(out[i].event), JSON.stringify(list[i][1]))
    assert(Object.isFrozen(out[i].event.message.content[0]))
  }
}

// Arch16 individual append loop, ms for the complete log.
function many({ agent }, sample) {
  const h = new agent.History()
  const start = performance.now()
  for (const row of source) h.append(row)
  sample?.many.push(performance.now() - start)
  assert.equal(hash(h.entries()), expected)
}

for (const measure of (mixed ? [many] : [one, many])) {
  for (let i = -2; i < 24; i++) {
    const ids = sdks.map((_, index) => index)
    if ((i + Number(order)) % 2) ids.reverse()
    for (const j of ids) measure(sdks[j], i < 0 ? null : samples[j])
  }
}
console.log(JSON.stringify({ samples, expected }))
