// Profile a built control in the same archive layout used by --host-pair.
// "phase" isolates the M3b capture sequence. "expand" compares both journals.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { captureGraph } from '../../packages/core/src/internal/rust-host/history-freeze.ts'
import { mixedRows } from './m3-mixed.mjs'
import { loadSdk } from './p1-agent-ab.mts'

assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('Offline workloads only') }
const [backend, fixture, mode = 'loop', control = 'target/m3c/control'] = process.argv.slice(2)
assert(['native', 'wasm'].includes(backend))
assert(['mixed', 'text'].includes(fixture))
assert(['loop', 'phase', 'expand'].includes(mode))
const events = fixture === 'mixed' ? mixedRows() : Array.from({ length: 10000 }, (_, i) => ({
  kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
    content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
}))
const now = performance.now.bind(performance)

function appendLoop(agent) {
  const h = new agent.History()
  let last
  for (const event of events) last = h.append(event)
  assert.equal(last.seq, events.length)
}

function phase(binding) {
  const times = [0, 0, 0, 0, 0]
  const rows = []
  const journal = new binding.RunHistoryHandle('{}')
  for (const event of events) {
    const a = now()
    const row = { seq: rows.length + 1, event: structuredClone(event), surfaceOp: 'append' }
    const b = now()
    const json = JSON.stringify(row)
    const c = now()
    const graph = captureGraph(row)
    const d = now()
    const n = journal.captureEntry(json, graph.facts, graph.arrays)
    const e = now()
    rows.push(row)
    for (const o of graph.objects) Object.freeze(o)
    const f = now()
    assert(n > 0)
    times[0] += b - a
    times[1] += c - b
    times[2] += d - c
    times[3] += e - d
    times[4] += f - e
  }
  return times
}

async function expansionPairs() {
  const runs = []
  let expected
  for (const root of [control, undefined]) {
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
    runs.push(() => {
      journal = undefined
      const h = new agent.History()
      const start = now()
      for (const event of events) h.append(event)
      const appended = now()
      assert.equal(journal.historyGeneration(), 0)
      const expanded = now()
      const packet = journal.snapshot()
      const hash = createHash('sha256').update(packet).digest('hex')
      expected ??= hash
      assert.equal(hash, expected)
      assert.equal(JSON.parse(packet).entries.length, events.length)
      assert.equal(h.entries().length, events.length)
      return [appended - start, expanded - appended, expanded - start]
    })
  }
  const results = [[], []]
  for (let i = -2; i < 24; i++) {
    for (const k of i % 2 ? [0, 1] : [1, 0]) {
      const times = runs[k]()
      if (i >= 0) results[k].push(times)
    }
  }
  console.log(JSON.stringify({ expected, results }))
}

if (mode === 'expand') {
  await expansionPairs()
} else {
  let binding
  const { agent } = await loadSdk(backend, value => { binding = value; return value }, control)
  for (let i = 0; i < 14; i++) {
    if (mode === 'phase') console.log(phase(binding).join(' '))
    else {
      const start = now()
      appendLoop(agent)
      console.log(now() - start)
    }
  }
}
