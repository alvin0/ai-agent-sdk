import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { ModelAdapter } from "../../packages/core/src/contract/adapter.ts"
import type { StreamChunk } from "../../packages/core/src/stream/chunk.ts"
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { defineAgent } from '../../packages/core/src/agent/define/definition.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { AgentMemory } from '../../packages/core/src/agent/memory/memory.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'

it('replays session resource reuse, reset, resume, and manual compaction', async () => {
  const definition = defineAgent({ id: 'session-fixture', provider: 'fixture', model: 'gpt-6-luna',
    instructions: 'Respond.', compaction: false })
  const registry = new ModelRegistry()
  const history = new History()
  const memory = new AgentMemory()
  const session = definition.createSession({ registry, history, memory, conversationId: 'session-fixture-id' })
  const reused = { history: session.history === history, memory: session.memory === memory }
  session.inject('pending fixture input')
  const snapshot = session.snapshot()
  const beforeReset = { conversationId: snapshot.conversationId, snapshotKeys: Object.keys(snapshot),
    pending: session.hasUnansweredInput(), events: snapshot.history.entries.map(entry => entry.event.kind),
    frozen: Object.isFrozen(snapshot), result: await session.compact() }
  session.reset()
  const afterReset = { changedConversation: session.conversationId !== snapshot.conversationId,
    changedHistory: session.history !== history, changedMemory: session.memory !== memory,
    pending: session.hasUnansweredInput(), events: session.history.entries().length, idle: !session.isRunning }
  await session.close()

  const resumed = definition.resumeSession({ registry, snapshot })
  const restored = { conversationId: resumed.conversationId, pending: resumed.hasUnansweredInput(),
    events: resumed.snapshot().history.entries.map(entry => entry.event.kind) }
  await resumed.close()
  const result = { reused, beforeReset, afterReset, restored }
  const fixture = new URL('../fixtures/parity/agent-definition/session-js-glue.json', import.meta.url)
  expect(result).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('captures session options and limits once without replaying getters on inject or reset', async () => {
  const definition = defineAgent({ id: 'snapshot-entry', instructions: 'Respond.' })
  const registry = new ModelRegistry()
  const reads: string[] = []
  const session = definition.createSession({
    get registry() { reads.push('registry'); return registry },
    get runtimeLimits() {
      reads.push('limits')
      return { get maxTotalTokens() { reads.push('tokens'); return 101 } }
    },
  })
  try {
    session.inject('first')
    session.reset()
    session.inject('second')
    expect(session.runtimeLimits.maxTotalTokens).toBe(101)
    expect(Object.isFrozen(session.runtimeLimits)).toBe(true)
    expect(reads).toEqual(['registry', 'limits', 'tokens'])
  } finally {
    await session.close()
  }
})

it('reuses an empty invocation grant only while session lease facts match', async () => {
  const session = defineAgent({ id: 'snapshot-lease', instructions: 'Respond.' })
    .createSession({ registry: new ModelRegistry() })
  const admit = vi.spyOn(requireRustRuntime(), 'admitSessionEntry')
  try {
    session.inject('open')
    session.inject('reuse')
    const calls = admit.mock.calls.length
    session.inject('same lease')
    expect(admit).toHaveBeenCalledTimes(calls)
    session.reset()
    session.inject('new lease')
    expect(admit.mock.calls.length).toBeGreaterThan(calls)
    session.inject('another')
    await session.close()
    expect(() => session.inject('closed')).toThrow('agent session is closed')
  } finally {
    admit.mockRestore()
    await session.close()
  }
})

it('binds distinct sessions independently and keeps the open receipt across changing turns', async () => {
  const definition = defineAgent({
    id: 'receipt', mode: 'basic', provider: 'fixture', model: 'gpt-6-luna', instructions: 'Respond.', compaction: false,
  })
  const registry = new ModelRegistry()
  let calls = 0
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      const text = 'response-' + ++calls
      yield { type: 'text-delta', index: 0, text }
      yield { type: 'block-end', index: 0, block: { type: 'text', text } }
      yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const host = vi.spyOn(requireRustRuntime(), 'sessionHost')
  const entries = vi.spyOn(requireRustRuntime(), 'admitSessionEntry')
  try {
    for (let index = 0; index < 2; index++) {
      const reads: string[] = []
      const session = definition.createSession({
        get registry() { reads.push('registry'); return registry },
        get compaction() { reads.push('compaction'); return false as const },
        get eventBufferLimits() {
          reads.push('buffer')
          return { get maxEvents() { reads.push('events'); return 512 }, get maxBytes() { reads.push('bytes'); return 65536 } }
        },
      })
      try {
        for (let n = 0; n < 3; n++) {
          const running = session.run('message-' + index + '-' + n, {
            get maxTokens() { reads.push('tokens-' + n); return 40 + n },
            get signal() { reads.push('signal-' + n); return new AbortController().signal },
          })
          expect(session.isRunning).toBe(true)
          expect((await running).text).toBe('response-' + (index * 3 + n + 1))
          expect(session.isRunning).toBe(false)
        }
      } finally { await session.close() }
      expect(reads).toEqual(['registry', 'compaction', 'buffer', 'events', 'bytes',
        'tokens-0', 'signal-0', 'tokens-1', 'signal-1', 'tokens-2', 'signal-2'])
    }
    expect(host).not.toHaveBeenCalled()
    const turns = entries.mock.calls.map(([packet]) => JSON.parse(packet).purpose.invocation).filter(Boolean)
    expect(turns).toHaveLength(6)
    expect(turns.map(turn => !!turn.open)).toEqual([true, false, false, true, false, false])
  } finally { entries.mockRestore(); host.mockRestore() }
})

it('scopes a continuing grant to an idle lease and the admitted method', async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: 'text-delta', index: 0, text: 'done' }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const session = defineAgent({
    id: 'grant', mode: 'basic', provider: 'fixture', model: 'gpt-6-luna', instructions: 'Respond.', compaction: false,
  }).createSession({ registry })
  const admit = vi.spyOn(requireRustRuntime(), 'admitSessionEntry')
  try {
    await session.run('open')
    const before = admit.mock.calls.length
    const running = session.run('continue')
    expect(admit).toHaveBeenCalledTimes(before)
    await expect(session.run('busy')).rejects.toThrow("agent session 'grant' is already running")
    expect((await running).text).toBe('done')
    const afterBusy = admit.mock.calls.length
    const stream = session.stream('switch')
    expect(admit).toHaveBeenCalledTimes(afterBusy + 1)
    for await (const _event of stream) { /* drain */ }
    expect((await stream.result).text).toBe('done')
    session.reset()
    const afterReset = admit.mock.calls.length
    await session.run('reopen')
    expect(admit.mock.calls.length).toBeGreaterThan(afterReset)
  } finally { admit.mockRestore(); await session.close() }
})

it('captures session option getters once and isolates an optional team notification failure', async () => {
  const reads: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: 'text-delta', index: 0, text: 'done' }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const port = {
    attach() {}, toolsFor() { return [] }, instructionsFor() { return 'work together' },
    observeInvocation(sender: string) { reads.push(sender); throw new Error('observer') },
  }
  const session = defineAgent({
    id: 'capture', mode: 'basic', provider: 'fixture', model: 'gpt-6-luna', instructions: 'Respond.', compaction: false,
  }).createSession({
    get registry() { reads.push('registry'); return registry },
    get lifecycleHooks() { reads.push('hooks'); return [] },
    get trace() {
      reads.push('trace')
      return { get traceId() {
        reads.push('traceId')
        return '0123456789abcdef0123456789abcdef' as import('../../packages/core/src/observation/context.ts').TraceId
      } }
    },
    get team() {
      reads.push('team')
      return { get team() { reads.push('port'); return port }, get name() { reads.push('name'); return 'member' } }
    },
    get runtimeLimits() {
      reads.push('limits')
      return { get maxModelRequestBytes() { reads.push('bytes'); return 1_048_576 } }
    },
  })
  try {
    expect(reads).toEqual(['registry', 'hooks', 'trace', 'team', 'limits', 'traceId', 'port', 'name', 'bytes'])
    reads.length = 0
    expect((await session.run('first')).text).toBe('done')
    expect((await session.run('second')).text).toBe('done')
    expect(reads).toEqual(['member', 'member'])
  } finally { await session.close() }
})

it('checks an injected role once on rejection and checks closure before touching the input', async () => {
  const session = defineAgent({ id: 'injection', instructions: 'Respond.' }).createSession({ registry: new ModelRegistry() })
  session.inject('open')
  const reads: string[] = []
  const input = { get role() { reads.push('role'); return 'assistant' } } as unknown as Parameters<typeof session.inject>[0]
  try {
    expect(() => session.inject(input)).toThrow('agent input message must have role user')
    expect(reads).toEqual(['role'])
    const host = vi.spyOn(requireRustRuntime(), 'sessionHost')
    try {
      session.snapshot()
      expect(host.mock.calls.filter(([packet]) => JSON.parse(packet).snapshot)).toHaveLength(1)
    } finally { host.mockRestore() }
  } finally { await session.close() }
  expect(() => session.inject(input)).toThrow('agent session is closed')
  expect(reads).toEqual(['role'])
})

it('captures the history marker as a data property without running a provider getter', async () => {
  const reads: string[] = []
  const registry = new ModelRegistry()
  class Offline extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      reads.push('stream')
      yield { type: 'text-delta', index: 0, text: 'ok' }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const marker = Symbol.for('@alvin0/ai-agent-sdk/provider-http-history-packet')
  Object.defineProperty(Offline.prototype, marker, {
    configurable: true, get() { reads.push('marker'); return true },
  })
  registry.registerAdapter(['fixture'], new Offline())
  const session = defineAgent({
    id: 'marker', mode: 'basic', provider: 'fixture', model: 'gpt-6-luna', instructions: 'Respond.', compaction: false,
  }).createSession({ registry })
  try {
    await session.run('first')
    Object.defineProperty(Offline.prototype, marker, { value: false })
    await session.run('second')
    expect(reads).toEqual(['stream', 'stream'])
  } finally { await session.close() }
})
