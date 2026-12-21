// Use arch17/window.py. The parent archive must include its matching carriers.
import assert from 'node:assert/strict'
import { history } from './arch16/stress.mjs'
import { loadSdk } from './p1-agent-ab.mts'

assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('Offline workloads only') }
const [lane, parent = 'target/m3e/control', order = '0'] = process.argv.slice(2)
assert(['typescript', 'native', 'wasm'].includes(lane))
const roots = lane === 'typescript' ? [undefined] : [parent, undefined]
if (order === '1') roots.reverse()
const hosts = []
for (const root of roots) hosts.push(await loadSdk(lane, undefined, root))
if (order === '1') hosts.reverse()
const samples = hosts.map(() => ({ compact: [] }))
let expected
for (let i = -2; i < 24; i++) {
  const indices = hosts.map((_, j) => j)
  if ((i + Number(order)) % 2) indices.reverse()
  for (const j of indices) {
    const { compact, remaining } = await history(hosts[j])
    expected ??= remaining
    assert.equal(remaining, expected)
    if (i >= 0) samples[j].compact.push(compact)
  }
}
console.log(JSON.stringify({ expected, samples }))
