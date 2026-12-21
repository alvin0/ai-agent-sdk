// Isolate host work from admission, execution policy, and packet transport.
// Capture actual public events once from the offline TS lane. No SDK calls
// inside the timed loop. JSON replay is a control, not a universal lower bound.
import assert from 'node:assert/strict'
import { performance } from 'node:perf_hooks'
import { pathToFileURL } from 'node:url'
import type * as Core from '@alvin0/ai-agent-sdk-core'
import type * as Agent from '@alvin0/ai-agent-sdk-core/agent'
import { freezePacket } from '../../packages/core/src/internal/rust-host/freeze-packet.ts'

const load = (name: string) => import(pathToFileURL('/tmp/sdk-baseline-65bdc1d/packages/core/dist/' + name).href)
const core = await load('index.js') as typeof Core
const agent = await load('agent.js') as typeof Agent
const usage = { type: 'usage', usage: { inputTokens: 120, outputTokens: 30, totalTokens: 150 } } as const
const read = (args: unknown) => {
  assert(args && typeof args === 'object' && 'row' in args && typeof args.row === 'number')
  return { row: args.row }
}
type Call = (name: string, args: { row: number }) => Promise<Agent.ExperimentalNestedToolResult>
async function program(call: Call, replies: Agent.ExperimentalNestedToolResult[]) {
  for (let row = 0; row < 4; row++) replies.push(await call('read', { row }))
  return { rows: replies.length }
}
async function* stream(first: boolean): AsyncGenerator<Core.StreamChunk> {
  if (first) {
    yield { type: 'block-end', index: 0, block: {
      type: 'tool-call', id: 'program-1' as Core.ToolCallId, name: 'program', arguments: '{}',
    } }
    yield usage
    yield { type: 'finish', reason: { kind: 'tool-calls' } }
  } else {
    const text = 'Four rows checked.'
    yield { type: 'text-delta', index: 0, text }
    yield { type: 'block-end', index: 0, block: { type: 'text', text } }
    yield usage
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}
const tools = new agent.ToolRegistry()
const expected: Agent.ExperimentalNestedToolResult[] = []
tools.register(agent.defineTool({ name: 'read', description: 'Read a row', parameters: { type: 'object' }, execute: read }))
tools.register(agent.defineTool({
  name: 'program', description: 'Read four rows', parameters: { type: 'object' },
  async execute(_, context) {
    const port = agent.experimentalNestedToolPort(context)
    assert(port)
    return program((name, args) => port.call(name, args), expected)
  },
}))
const registry = new core.ModelRegistry()
let calls = 0
registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
  override stream() { return stream(calls++ === 0) }
}())
const history = new agent.History()
history.append({ kind: 'user', message: core.createTextMessage('Check the rows.') })
const events: { readonly type: string }[] = []
for await (const event of agent.runTurn({
  config: { provider: 'benchmark', model: 'gpt-6-luna' }, registry, history, tools,
  experimentalPrograms: [{ tool: 'program', allow: ['read'], maxCalls: 4, exposure: 'code-only' }],
})) {
  events.push(event)
  if (event.type === 'turn-end') break
}
const packet = JSON.stringify(events)
assert.equal(calls, 2)
assert.equal(expected.length, 4)
assert.equal(events.at(-1)?.type, 'turn-end')
async function replay(materialize: boolean) {
  const replies: Agent.ExperimentalNestedToolResult[] = []
  let chunks = 0
  for await (const _ of stream(true)) chunks++
  await program(async (_, args) => ({ ok: true, value: read(args), schema: 'unchecked' }), replies)
  for await (const _ of stream(false)) chunks++
  const batch = materialize ? freezePacket(JSON.parse(packet) as typeof events) : events
  let frames = 0
  for await (const _ of batch) frames++
  return { chunks, frames, replies }
}
for (const materialize of [false, true]) {
  const check: Awaited<ReturnType<typeof replay>> = { chunks: 7, frames: events.length, replies: expected }
  assert.deepEqual(await replay(materialize), check)
  for (let i = 0; i < 200; i++) await replay(materialize)
  const samples = []
  for (let i = 0; i < 33; i++) {
    const start = performance.now()
    let output
    for (let j = 0; j < 100; j++) output = await replay(materialize)
    samples.push((performance.now() - start) / 100)
    assert.deepEqual(output, check)
  }
  samples.sort((a, b) => a - b)
  console.log({ materialize, frames: events.length, chars: packet.length, median: samples[16], q1: samples[8], q3: samples[24] })
}
