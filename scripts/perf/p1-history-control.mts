// Offline control for the public history-128 workload. No SDK call in the timed
// controls. Known replay slots come from the checked TypeScript result.
import assert from 'node:assert/strict'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import type * as Core from '@alvin0/ai-agent-sdk-core'
import type * as Agent from '@alvin0/ai-agent-sdk-core/agent'

const root = '/tmp/sdk-baseline-65bdc1d/packages/core/dist/'
const load = (name: string) => import(pathToFileURL(root + name).href)
const core = await load('index.js') as typeof Core
const agent = await load('agent.js') as typeof Agent
const count = 128
const message = (id: string, text: string) => ({ ...core.createTextMessage(text), id: id as Core.Message['id'] })
const entries: Agent.HistoryEntry[] = Array.from({ length: count }, (_, index) => ({
  seq: index + 1,
  event: { kind: 'user', message: message(`note-${index}`, `Finding ${index} about the cache rollout.`) },
  surfaceOp: 'append',
}))
const summaries = count / 32
for (let group = 0; group < summaries; group++) {
  const from = group * 16 + 1
  const to = from + 15
  const targets = Array.from({ length: 16 }, (_, offset) => from + offset)
  entries.push({
    seq: entries.length + 1,
    event: { kind: 'user', message: message(`summary-${group}`, `Summary of findings ${from} to ${to}.`) },
    surfaceOp: { op: 'replace', from, to, ...(group % 2 ? { targets } : {}) },
  })
}
const expected = agent.projectHistorySurface(entries)
const slots = expected.map(row => row.seq - 1)
assert.equal(slots.length, 68)
function materialize() {
  const output = new Array<(typeof expected)[number]>(slots.length)
  for (let index = 0; index < slots.length; index++) {
    const entry = entries[slots[index]!]!
    const event = entry.event as { message: Core.Message }
    output[index] = Object.freeze({ seq: entry.seq, message: event.message })
  }
  return Object.freeze(output)
}
function readAndMaterialize() {
  let messages = 0
  for (const row of entries) {
    const op = row.surfaceOp
    if (row.event.kind === 'user' && row.event.message && row.seq > 0) messages++
    if (op !== 'append' && op !== undefined && op.from <= op.to) messages -= op.targets?.length ?? (op.to - op.from + 1)
  }
  if (messages !== slots.length) throw new Error('Incorrect projection length')
  return materialize()
}
const controls = { materialize, readAndMaterialize, baseline: () => agent.projectHistorySurface(entries) }
const samples = new Map<string, number[]>()
for (let round = -3; round < 33; round++) {
  const order = Object.entries(controls)
  for (let i = 0; i < round % 3; i++) order.push(order.shift()!)
  for (const [name, measure] of order) {
    const times = samples.get(name) ?? []
    let result = expected
    const start = performance.now()
    for (let i = 0; i < 200; i++) result = await measure()
    const elapsed = (performance.now() - start) / 200
    assert.deepEqual(result, expected)
    assert(result.every((row, index) => row.message === expected[index]?.message && Object.isFrozen(row)))
    assert(Object.isFrozen(result))
    if (round >= 0) times.push(elapsed)
    samples.set(name, times)
  }
}
for (const [name, times] of samples) {
  times.sort((a, b) => a - b)
  console.log(name, { median: times[16], min: times[0], max: times[32] })
}
