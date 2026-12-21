// Use scripts/perf/arch17/window.py. Output per host and sample in µs:
// first entries(), second entries(), following append, complete cycle.
import assert from 'node:assert/strict'
import { loadSdk } from './p1-agent-ab.mts'

assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('Offline workloads only') }
const [lane, order = '0', control = 'target/m3e0/control'] = process.argv.slice(2)
assert(['typescript', 'native', 'wasm'].includes(lane))
assert(['0', '1'].includes(order))
const roots = lane === 'typescript' ? [undefined] : [control, undefined]
const hosts = []
const input = Array.from({ length: 10040 }, (_, i) => ({
  kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
    content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
}))
for (const root of +order ? roots.reverse() : roots) {
  const { agent } = await loadSdk(lane, undefined, root)
  const h = new agent.History()
  for (const e of input.slice(0, 10000)) h.append(e)
  hosts.push({ h, data: [] })
}
if (+order) hosts.reverse()
for (let i = 0; i < 32; i++) {
  for (const { h, data } of (i + Number(order)) % 2 ? [...hosts].reverse() : hosts) {
    const start = performance.now()
    const rows = h.entries()
    const mid = performance.now()
    const second = h.entries()
    const last = performance.now()
    const tail = h.append(input[10000 + i])
    const end = performance.now()
    assert.equal(rows.length, 10000 + i)
    assert.equal(second.length, rows.length)
    assert.equal(tail.seq, rows.length + 1)
    assert(Object.isFrozen(rows))
    if (i >= 8) data.push([mid - start, last - mid, end - last, end - start].map(x => x * 1000))
  }
}
console.log(JSON.stringify(hosts.map(h => h.data)))
