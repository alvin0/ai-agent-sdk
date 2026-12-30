import { expect, it, onTestFinished } from 'vitest'
import { createAgentRuntime, ModelAdapter, type GenerateOptions, type ModelInvocationContext,
  type ObservationEvent, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { answer } from './upgrade-fixture'

type Operation = 'normal' | 'abort' | 'inject' | 'replace'
type Port = NonNullable<ModelInvocationContext['observation']>

class Model extends ModelAdapter {
  calls = 0
  onFirst?: (port: Port) => void

  override async resolveModel(provider: string, id: string) {
    return { provider, id, name: id, inputModalities: ['text' as const], context: { contextWindow: 32000 } }
  }

  override async *stream(_request: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    if (++this.calls === 1) this.onFirst?.(context!.observation!)
    yield* answer()
  }
}

function install(port: Port, exported: string[], opened: string[]) {
  const open = port.openSpan.bind(port)
  const capture = port.capture.bind(port)
  port.openSpan = input => {
    opened.push(input.name)
    return open(input)
  }
  port.capture = event => {
    exported.push(event.name + '.' + event.phase)
    return capture(event)
  }
}

function checkHistory(events: readonly ObservationEvent[]) {
  const spans = new Map<string, ObservationEvent>()
  const ids = new Set<string>()
  const root = events[0]!
  expect(root.name).toBe('sdk.agent.run')
  expect(root.phase).toBe('start')
  for (const [i, event] of events.entries()) {
    expect(event.sequence).toBe(i + 1)
    expect(ids.has(event.eventId)).toBe(false)
    ids.add(event.eventId)
    const { traceId, spanId, parentSpanId } = event.correlation
    expect(traceId).toBe(root.correlation.traceId)
    expect(event.correlation.runId).toBe(root.correlation.runId)
    expect(spanId).toMatch(/^[a-f0-9]{16}$/)
    if (event.phase === 'start') {
      expect(spans.has(spanId)).toBe(false)
      if (i > 0) expect(spans.has(parentSpanId!)).toBe(true)
      spans.set(spanId, event)
    } else if (event.phase === 'end') {
      const first = spans.get(spanId)!
      expect(event.correlation).toEqual(first.correlation)
      expect(event.monotonicMs).toBeGreaterThanOrEqual(first.monotonicMs)
      expect(event.occurredAt >= first.occurredAt).toBe(true)
      spans.delete(spanId)
    }
  }
  expect(spans.size).toBe(0)
}

const begin = ['agent.run.start', 'skill.operation.start', 'skill.operation.end', 'memory.operation.start',
  'memory.operation.end', 'agent.turn.start']
const step = ['hook.call.start', 'memory.operation.start', 'memory.operation.end', 'hook.call.end',
  'model.call.start', 'model.call.end']
const end = ['agent.turn.end', 'agent.run.end']

async function scenario(operation: Operation) {
  const model = new Model()
  const plugin = defineModelProviderPlugin({
    id: 'fixture', family: 'fixture', displayName: 'Fixture', routes: ['p'],
    setup(registry) { registry.registerAdapter(model) },
  })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  const session = runtime.agent({ id: 'a', instructions: 'Read.', model: { provider: 'p', id: 'test' } })
    .createSession({})
  const exported: string[] = [], opened: string[] = []
  const caller = new AbortController()
  const history = () => runtime.diagnostics().events.filter(event => event.name !== 'sdk.log')
  let during: ObservationEvent[] = []
  model.onFirst = port => {
    during = history()
    if (operation === 'replace') install(port, exported, opened)
    if (operation === 'abort') caller.abort()
    if (operation === 'inject' || operation === 'replace') session.inject('again')
  }
  onTestFinished(async () => { await session.close(); await runtime.close() })
  const pending = session.run('first', { signal: caller.signal })
  const start = history()
  const result = await pending.then(r => r.text, (error: { code?: string }) => error.code)
  const final = history()
  const twice = operation === 'inject' || operation === 'replace'
  const order = [...begin, ...step, ...twice ? step : [], ...end].map(name => 'sdk.' + name)
  expect(model.calls).toBe(twice ? 2 : 1)
  expect(result).toBe(operation === 'abort' ? 'AGENT_RUN_FAILED' : 'ok')
  expect(start).toHaveLength(1)
  expect(during).toHaveLength(11)
  expect(final.map(event => event.name + '.' + event.phase)).toEqual(order)
  expect(opened).toEqual(operation === 'replace' ? ['sdk.hook.call', 'sdk.memory.operation', 'sdk.model.call'] : [])
  expect(exported).toEqual(operation === 'replace' ? order.slice(during.length) : [])
  checkHistory(final)
  expect(final.slice(0, start.length)).toEqual(start)
  expect(final.slice(0, during.length)).toEqual(during)
}

it.each(['normal', 'abort', 'inject', 'replace'] as const)('tracks local spans through %s', scenario)
