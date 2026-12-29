import { expect, it, vi } from 'vitest'
import { createTextMessage, ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineTool, experimentalNestedToolPort, History, runTurn, ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

type Resume = (kind: number, id: number, data: string) => string
function unpack(packet: {
  listen?: [string, number]
  delta?: [number, string, number, number, number, string, number]
}) {
  if (Array.isArray(packet)) return packet
  if (packet.listen) return [{ kind: 'listened' }, [], ...packet.listen]
  if (!packet.delta) throw new Error("unknown turn receipt")
  const [index, text, callStartedAt, openedAt, lastReadAt, at, ms] = packet.delta
  const chunks = [{ type: "text-delta", index, text }]
  return [{ kind: "model", chunks, wait: { callStartedAt, openedAt, lastReadAt }, eof: false }, [], at, ms]
}

function receipts([kind, id, data]: Parameters<Resume>) {
  expect(kind).toBe(0)
  const packet = JSON.parse(data)
  const [first, rest, at, ms] = unpack(packet)
  expect(typeof at).toBe('string')
  expect(Number.isFinite(ms)).toBe(true)
  expect(first).not.toHaveProperty('id')
  return [{ id, ...first }, ...rest]
}

function catalog(width: number) {
  const registry = new ModelRegistry()
  const registration = registry.registerAdapter(['offline'], new class extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Done' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const tools = new ToolRegistry()
  const allow = Array.from({ length: width }, (_, i) => 'read_' + i)
  for (const name of [...allow, 'program']) {
    tools.register(defineTool({ name, description: name, parameters: { type: 'object' }, execute: () => 1 }))
  }
  const history = new History()
  const row = history.append({ kind: 'user', message: createTextMessage('Inspect') })
  return { registration, registry, history, row, tools, allow }
}

function verifyAdmission(calls: Parameters<Resume>[]) {
  const replies = calls.flatMap(receipts)
  const captures = replies.filter(reply => reply.kind === 'modelCatalogCaptured')
  expect(captures).toHaveLength(1)
  expect(captures[0].snapshot.paired).toBe(true)
  // Context, renderer, retraction and model-catalog ordinals stay reserved. The consumer hears the starts of the
  // turn and of the step first.
  const reply = replies.findIndex(reply => reply.kind === 'model')
  expect(replies.slice(0, reply).filter(reply => reply.kind === 'listened')).toHaveLength(2)
  expect(replies[reply].id).toBe(6)
}

it('admits a cold program catalog, grants and shared journal in one start call', async () => {
  const runtime = requireRustRuntime() as unknown as {
    AgentSessionEngine: { prototype: { startTurn(packet: string, history: object): string; resumeTurn: Resume } }
    RunEventsHandle: new (...args: number[]) => object
  }
  const start = vi.spyOn(runtime.AgentSessionEngine.prototype, 'startTurn')
  const resumeTurn = vi.spyOn(runtime.AgentSessionEngine.prototype, 'resumeTurn')
  const queues = runtime.RunEventsHandle
  let count = 0
  runtime.RunEventsHandle = new Proxy(queues, {
    construct(target, args, receiver) {
      count++
      return Reflect.construct(target, args, receiver)
    },
  })
  try {
    for (const width of [1, 16]) {
      const { registration, registry, history, row, tools, allow } = catalog(width)
      start.mockClear()
      resumeTurn.mockClear()
      let text: string | undefined
      for await (const event of runTurn({
        config: { provider: 'offline', model: 'gpt-6-luna' }, registry, history, tools,
        experimentalPrograms: [{ tool: 'program', allow, maxCalls: 4, exposure: 'code-only' }],
      })) {
        if (event.type === 'turn-end') text = event.outcome.text
      }
      expect(text).toBe('Done')
      expect(start).toHaveBeenCalledTimes(1)
      verifyAdmission(resumeTurn.mock.calls)
      const [packet, journal] = start.mock.calls[0]!
      expect(journal).toBeDefined()
      const parsed = JSON.parse(packet)
      expect(parsed.config.tools).toHaveLength(width + 1)
      expect(parsed.command.programs.grants[0].allow).toHaveLength(width)
      expect(history.entries()[0]).toBe(row)
      registration()
      registration()
      expect(() => registration.replace(['next'])).toThrow(expect.objectContaining({ code: 'REGISTRATION_DISPOSED' }))
    }
    expect(count).toBe(0)
  } finally {
    runtime.RunEventsHandle = queues
    resumeTurn.mockRestore()
    start.mockRestore()
  }
})

async function nested(parsed: boolean) {
  let round = 0
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], new class extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      if (++round === 1) {
        yield { type: 'block-end', index: 0, block: {
          type: 'tool-call', name: 'program', id: ToolCallId('start'), arguments: '{}',
        } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else {
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Done' } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }
  }())
  const tools = new ToolRegistry()
  const results: unknown[] = []
  const signals: AbortSignal[] = []
  let during: boolean[] = []
  tools.register(defineTool({
    name: 'read', description: 'read', parameters: { type: 'object' },
    ...(parsed ? { parse: (value: unknown) => value } : {}),
    execute(value: unknown, context) {
      signals.push(context.signal)
      return { i: (value as { i: number }).i }
    },
  }))
  tools.register(defineTool({
    name: 'program', description: 'program', parameters: { type: 'object' },
    async execute(_, context) {
      signals.push(context.signal)
      const port = experimentalNestedToolPort(context)!
      for (let i = 0; i < 4; ++i) results.push(await port.call('read', { i }))
      during = signals.map(signal => signal.aborted)
      return 'complete'
    },
  }))
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Read') })
  for await (const event of runTurn({
    config: { provider: 'offline', model: 'gpt-6-luna' }, registry, history, tools,
    experimentalPrograms: [{ tool: 'program', allow: ['read'], maxCalls: 4, exposure: 'code-only' }],
  })) {
    if (event.type === 'turn-end') expect(event.outcome.text).toBe('Done')
  }
  // 65bdc1d keeps child signals distinct and live until program close.
  expect(new Set(signals).size).toBe(5)
  expect(during).toEqual(Array(5).fill(false))
  expect(signals.map(signal => signal.reason?.message)).toEqual([
    'turn event consumer stopped', ...Array(4).fill('program closed'),
  ])
  expect(results).toEqual(Array.from({ length: 4 }, (_, i) => ({ ok: true, value: { i }, schema: 'unchecked' })))
}

it('resumes once per plain child, retaining the parser revocation boundary', async () => {
  const runtime = requireRustRuntime() as unknown as {
    AgentSessionEngine: { prototype: { resumeTurn: Resume; resumeProgramChild(id: number, input: string): string } }
  }
  const turn = vi.spyOn(runtime.AgentSessionEngine.prototype, 'resumeTurn')
  const resume = vi.spyOn(runtime.AgentSessionEngine.prototype, 'resumeProgramChild')
  try {
    for (const parsed of [false, true]) {
      turn.mockClear()
      resume.mockClear()
      await nested(parsed)
      const replies = turn.mock.calls.flatMap(receipts)
      expect(replies.filter(reply => reply.kind === 'toolStarted')).toHaveLength(0)
      expect(replies.filter(reply => reply.kind === 'toolsSettled')).toHaveLength(1)
      const captures = replies.filter(reply => reply.kind === 'modelCatalogCaptured')
      expect(captures).toHaveLength(2)
      const [first, second] = captures
      expect(first.snapshot.programFacts.map((row: { name: string }) => row.name)).toEqual(['read', 'program'])
      expect(second.snapshot).not.toHaveProperty('programFacts')
      expect(second.snapshot.catalogRef).toEqual({ version: first.id, generations: [0, 1] })
      expect(second.snapshot.tools).toEqual([])
      expect(resume).toHaveBeenCalledTimes(parsed ? 8 : 4)
    }
  } finally {
    turn.mockRestore()
    resume.mockRestore()
  }
})

it('reads the program entry once when iteration starts', async () => {
  const calls: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], new class extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      calls.push('model')
      if (calls.length === 1) {
        yield { type: 'block-end', index: 0, block: {
          type: 'tool-call', name: 'program', id: ToolCallId('start'), arguments: '{}',
        } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else {
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Done' } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }
  }())
  const tools = new ToolRegistry()
  const parameters = { type: 'object' as const }
  tools.register(defineTool({
    name: 'read', description: 'read', parameters,
    execute() { calls.push('read'); return 'ok' },
  }))
  tools.register(defineTool({
    name: 'program', description: 'program', parameters,
    isConcurrencySafe() { calls.push('classify'); return false },
    async execute(_, context) {
      calls.push('execute')
      const result = await experimentalNestedToolPort(context)!.call('read', {})
      return result.ok
    },
  }))
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Inspect') })
  const allow: string[] = []
  const config = { provider: 'unavailable', model: 'gpt-6-luna' }
  const grants = [{ tool: 'program', allow, get maxCalls() { reads.push('limit'); return 1 } }]
  const reads: string[] = []
  const events = runTurn({
    registry, history, tools, get config() { reads.push('config'); return config },
    get experimentalPrograms() { reads.push('grants'); return grants },
  })
  expect(reads).toEqual([])
  expect(calls).toEqual([])
  config.provider = 'offline'
  allow.push('read')
  for await (const event of events) {
    if (event.type === 'turn-end') expect(event.outcome.text).toBe('Done')
  }
  expect(calls).toEqual(['model', 'classify', 'execute', 'read', 'model'])
  expect(reads.slice().sort()).toEqual(['config', 'grants', 'limit'])
})

it('publishes separate frozen text views with the original UTF-16 units', () => {
  const message = createTextMessage('a\udfff')
  const other = createTextMessage('a\udfff')
  expect(message.id).not.toBe(other.id)
  expect(message.content).toEqual([{ type: 'text', text: 'a\udfff' }])
  expect(Object.keys(message)).toEqual(['role', 'content', 'source', 'id'])
  expect([message, message.content, message.content[0], message.source].every(Object.isFrozen)).toBe(true)
})

it.each(['reinstall', 'override', 'view'])(
  'observes live catalog calls and invalidates changed identities on %s', async change => {
  const runtime = requireRustRuntime() as unknown as { AgentSessionEngine: { prototype: { resumeTurn: Resume } } }
  const turn = vi.spyOn(runtime.AgentSessionEngine.prototype, 'resumeTurn')
  try {
    const tools = new ToolRegistry()
    const registry = new ModelRegistry()
    const names = tools.names.bind(tools)
    const calls: string[] = []
    const install = (description: string) => tools.register(defineTool({
      name: 'read', description, parameters: { type: 'object', title: description }, execute: () => 1,
    }))
    tools.register(defineTool({
      name: 'program', description: 'program', parameters: { type: 'object' },
      execute() {
        if (change === 'reinstall') { remove(); install('replacement'); remove() }
        if (change === 'override') tools.names = () => { calls.push('names'); return names() }
        return 'ok'
      },
    }))
    const remove = install('original')
    let round = 0
    registry.registerAdapter(['offline'], new class extends ModelAdapter {
      override async *stream(): AsyncIterable<StreamChunk> {
        if (++round === 1) {
          yield { type: 'block-end', index: 0, block: {
            type: 'tool-call', name: 'program', id: ToolCallId('start'), arguments: '{}',
          } }
          yield { type: 'finish', reason: { kind: 'tool-calls' } }
        } else {
          yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Done' } }
          yield { type: 'finish', reason: { kind: 'stop' } }
        }
      }
    }())
    const history = new History()
    history.append({ kind: 'user', message: createTextMessage('Read') })
    for await (const event of runTurn({
      config: { provider: 'offline', model: 'gpt-6-luna' }, registry, history,
      tools: change === 'view' ? tools.view({ allow: ['program', 'read'] }) : tools,
      experimentalPrograms: [{ tool: 'program', allow: ['read'], maxCalls: 4, exposure: 'code-only' }],
    })) {
      if (event.type === 'turn-end') expect(event.outcome.text).toBe('Done')
    }
    const captures = turn.mock.calls.flatMap(receipts).filter(reply => reply.kind === 'modelCatalogCaptured')
    expect(captures).toHaveLength(2)
    if (change === 'reinstall') {
      expect(captures[1].snapshot).not.toHaveProperty('catalogRef')
      expect(captures[1].snapshot.programFacts[1].parameters.title).toBe('replacement')
    } else {
      expect(captures[1].snapshot.catalogRef.version).toBe(captures[0].id)
      expect(calls).toEqual(change === 'override' ? ['names', 'names'] : [])
    }
  } finally {
    turn.mockRestore()
  }
})
