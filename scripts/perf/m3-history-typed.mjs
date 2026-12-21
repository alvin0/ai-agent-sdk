// Diagnostic only. Capture the real history handle and request the entire
// typed log. Run under arch17/window.py with the M3d archive.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { loadSdk } from './p1-agent-ab.mts'
import { mixedRows } from './m3-mixed.mjs'

assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('Offline workloads only') }
const [backend, control = 'target/m3e0/control', order = '0'] = process.argv.slice(2)
assert(['native', 'wasm'].includes(backend))
const data = mixedRows()
const hash = packet => createHash('sha256').update(packet).digest('hex')
const entries = data.map((event, i) => ({ seq: i + 1, event, surfaceOp: 'append' }))
const expected = hash(JSON.stringify({ version: 1, entries }))
const measure = []
let controlHash
const roots = [control, undefined]
if (order === '1') roots.reverse()
for (const root of roots) {
  let journal
  const { agent } = await loadSdk(backend, binding => ({
    ...binding,
    RunHistoryHandle: new Proxy(binding.RunHistoryHandle, {
      construct(target, args) {
        journal = Reflect.construct(target, args)
        return journal
      },
    }),
  }), root)
  measure.push(() => {
    journal = undefined
    const h = new agent.History()
    const a = performance.now()
    for (const event of data) h.append(event)
    const b = performance.now()
    journal.historyView('{"after":0,"surface":false}')
    const c = performance.now()
    const packet = journal.snapshot()
    const d = performance.now()
    const digest = hash(packet)
    if (root) controlHash ??= digest
    assert.equal(digest, root ? controlHash : expected)
    assert.equal(JSON.parse(packet).entries.length, 10000)
    assert.equal(h.entries().length, 10000)
    return [b - a, c - b, c - a, d - c]
  })
}
const results = [[], []]
for (let i = -2; i < 24; i++) {
  for (const k of i % 2 ? [0, 1] : [1, 0]) {
    const times = measure[k]()
    if (i >= 0) results[k].push(times)
  }
}
if (order === '1') results.reverse()
console.log(JSON.stringify({ expected, controlHash, results }))
