// Run under scripts/perf/arch17/window.py with the same archive as --host-pair.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { define, registry, text } from './arch16/common.mjs'
import { mixedRows } from './m3-mixed.mjs'
import { canonicalJson, engineStarts, loadSdk } from './p1-agent-ab.mts'

assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('Offline workloads only') }
const [lane, order = '0', control = 'target/m3d/control'] = process.argv.slice(2)
assert(['typescript', 'native', 'wasm'].includes(lane))
assert(['0', '1'].includes(order))
const roots = lane === 'typescript' ? [undefined] : order === '1' ? [undefined, control] : [control, undefined]
const sdks = []
for (const root of roots) sdks.push(await loadSdk(lane, undefined, root))
if (order === '1') sdks.reverse()
const notes = Array.from({ length: 10000 }, (_, i) => ({
  kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
    content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
}))
const mixed = mixedRows()
const now = () => performance.now()
const hash = value => createHash('sha256').update(JSON.stringify(value)).digest('hex')
const expected = [notes, mixed].map(rows => hash(rows.flatMap(({ message }, i) => message ? [{ seq: i + 1, message }] : [])))
const samples = sdks.map(() => ({}))
const expectedRows = mixed.map((event, i) => ({ seq: i + 1, event, surfaceOp: 'append' }))
const snapshot = hash(expectedRows)
const packetHash = hash({ version: 1, entries: expectedRows })
let controlHash
async function measure(sdk, sample) {
  const { agent } = sdk
  const h = new agent.History()
  const start = now()
  for (const row of notes) h.append(row)
  const appended = now()
  const entries = h.entries()
  const t = now()
  const surface = agent.projectHistorySurface(entries)
  const projected = now()
  assert.equal(hash(surface), expected[0])
  assert.equal(surface[0].message, entries[0].event.message)
  const history = new agent.History()
  const m = now()
  for (const row of mixed) history.append(row)
  const ready = now()
  const session = define(sdk).createSession({ history, registry: registry(sdk, () => text()) })
  const controller = new AbortController()
  const engines = engineStarts.AgentSessionEngine
  const attach = now()
  // run() attaches the shared journal synchronously. Read it before the
  // scheduled drive can issue a model request or append any further rows.
  const pending = session.run('Check.', { signal: controller.signal })
  try {
    const a = now()
    const first = history.surface()
    const b = now()
    const second = history.surface()
    const c = now()
    const packet = history.snapshot()
    const d = now()
    if (lane !== 'typescript') assert.equal(engineStarts.AgentSessionEngine, engines + 1)
    assert.equal(hash(first), expected[1])
    assert.equal(hash(second), expected[1])
    assert(first.every((node, i) => Object.isFrozen(node) && node.message === second[i].message))
    // The archived parent may have the pre-M3e-0 ordering bug. Record
    // that digest separately. The installed SDK must match TS byte for byte.
    const digest = hash(packet.entries)
    if (lane !== 'typescript' && sdk === sdks[0]) {
      if (!controlHash) assert(canonicalJson(packet.entries) === canonicalJson(expectedRows))
      controlHash ??= digest
      assert.equal(digest, controlHash)
    } else {
      assert.equal(digest, snapshot)
      assert.equal(hash(packet), packetHash)
    }
    if (sample) for (const [key, value] of Object.entries({
      append: appended - start, entries: t - appended, project: projected - t, total: projected - start,
      mixed: ready - m, attach: a - attach, first: b - a, second: c - b, snapshot: d - c, throughSnapshot: d - attach,
    })) (sample[key] ??= []).push(value)
  } finally {
    controller.abort()
    try { await assert.rejects(pending, /aborted/i) } finally { await session.close() }
  }
}
for (let i = -2; i < Number(process.env.M3_PAIRS ?? 24); i++) {
  const ids = sdks.map((_, index) => index)
  if ((i + Number(order)) % 2) ids.reverse()
  for (const j of ids) await measure(sdks[j], i < 0 ? null : samples[j])
}
console.log(JSON.stringify({ samples, expected, snapshot, packetHash, controlHash }))
