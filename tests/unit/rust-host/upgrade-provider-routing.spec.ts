import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent, ModelAdapter, ModelError, ModelRegistry, withFailover,
  type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = JSON.parse(readFileSync(join(root, 'routing.json'), 'utf8')) as Record<string, unknown>

class Echo extends ModelAdapter {
  override async *stream(): AsyncIterable<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
}

function attempt(action: () => unknown) {
  try { action(); return null } catch (error) {
    const { code, message } = error as { code: string, message: string }
    return { code, message }
  }
}

it('publishes adapter aliases atomically, including failed replacements and disposal', () => {
  const registry = new ModelRegistry()
  const events: unknown[] = []
  const ids = () => registry.listProviders().map(provider => provider.id)
  const stop = registry.onAdaptersUpdated(() => events.push(ids()))
  const model = new Echo()
  const register = (routes: string[]) => registry.registerAdapter(routes, model)
  const first = register(['a', 'alias'])
  const second = register(['b'])
  const initial = registry.listProviders()
  const rejected = [
    attempt(() => register([])),
    attempt(() => register([''])),
    attempt(() => register(['repeat', 'repeat'])),
    attempt(() => register(['z', 'b'])),
    attempt(() => first.replace(['x', 'b'])),
  ]
  const retained = ids()
  first.replace(['alias', 'new'])
  first.replace(['alias', 'new'])
  const empty = attempt(() => first.replace([]))
  first()
  const third = register(['a', 'alias'])
  first()
  const stale = attempt(() => first.replace(['free']))
  const after = ids()
  second()
  stop()
  third()
  const report = { initial, rejected, retained, empty, stale, after, events, final: ids() }
  expect(report).toEqual(fixture.registry)
})

function pool(trace: unknown[], mode: string) {
  let now = 0
  class Member extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      trace.push({ sent: input.provider, model: input.model })
      if (input.provider === 'first') throw new ModelError('invalid', 'INVALID_REQUEST')
      if (mode === 'exhaust' || mode === 'skip') throw new ModelError('bad key', 'AUTH')
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const adapter = withFailover([
    { provider: 'first', model: 'a', id: 'primary', adapter: new Member() },
    { provider: 'spare', model: 'b', id: 'fallback', adapter: new Member() },
  ], {
    now() { trace.push({ now }); return now },
    shouldFailover(failure) {
      trace.push({ consider: failure.code })
      if (mode === 'broken') throw new Error('predicate failed')
      return mode !== 'deny' && (mode !== 'skip' || failure.code !== 'AUTH')
    },
    cooldownMs(failure) {
      trace.push({ cooldown: failure.code })
      if (mode === 'clock') throw new Error('delay failed')
      return 25
    },
    onFailover({ provider, from, to, failure, cooldownMs }) {
      trace.push({ provider, from, to: to ?? null, code: failure.code, cooldownMs })
      throw new Error('failed notification')
    },
  })
  return async (tick: number) => {
    now = tick
    const input = { provider: 'pool', model: 'auto', messages: [] }
    try {
      for await (const chunk of adapter.stream(input)) {
        if (chunk.type === 'finish' && chunk.reason.kind === 'error') {
          trace.push({ error: chunk.reason.failure.code })
        } else trace.push(chunk.type)
      }
    } catch (error) { trace.push({ error: (error as ModelError).code }) }
  }
}

it('checks custom predicates, delay, failover identity, exhaustion, callback failures and the cooldown boundary',
  async () => {
    const report: unknown[] = []
    for (const mode of ['allow', 'deny', 'skip', 'exhaust', 'broken', 'clock']) {
      const trace: unknown[] = []
      const invoke = pool(trace, mode)
      for (const now of [0, 24, 25]) await invoke(now)
      report.push({ mode, trace })
    }
    expect(report).toEqual(fixture.policy)
  })

it('requires distinct member ids for two accounts behind one provider', () => {
  class Same extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
  }
  const member = { provider: 'same', adapter: new Same() }
  const diagnostic = 'withFailover members need distinct ids (set `id` for members sharing a provider)'
  expect(() => withFailover([member, member])).toThrowError(new TypeError(diagnostic))
  const named = { ...member, id: 'a' }
  expect(() => withFailover([named, named])).toThrowError(new TypeError(diagnostic))
  expect(() => withFailover([named, { ...member, id: 'b' }])).not.toThrow()
})

function configured(calls: unknown[]) {
  class Member extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      const replay = input.messages.filter(m => m.role === 'assistant')
        .map(m => m.source.kind === 'model' ? m.source.replayState ?? null : null)
      const text = input.model
      calls.push({ member: text, replay })
      if (calls.length === 2) throw new ModelError('switch', 'TRANSPORT')
      yield { type: 'block-start', index: 0, blockType: 'text' }
      yield { type: 'text-delta', index: 0, text }
      yield { type: 'block-end', index: 0, block: { type: 'text', text } }
      yield { type: 'finish', reason: { kind: 'stop' }, replayState: {
        response: { protocol: text }, blocks: [{ thoughtSignature: 'fixture-' + text }],
      } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['pool'], withFailover([
    { provider: 'shared', id: 'main', model: 'alpha', adapter: new Member() },
    { provider: 'shared', id: 'spare', model: 'beta', adapter: new Member() },
  ], { now: () => 10, cooldownMs: () => 0 }))
  return registry
}

it('isolates a member’s replay envelope across failure and a return to the primary', async () => {
  const calls: unknown[] = []
  const registry = configured(calls)
  const agent = defineAgent({ id: 'offline', instructions: 'help', provider: 'pool', model: 'auto' })
  const session = agent.createSession({ registry })
  const answers: string[] = []
  try {
    for (const input of ['one', 'switch', 'back']) answers.push((await session.run(input)).text)
  } finally { await session.close() }
  expect({ calls, answers }).toEqual(fixture.replay)
})
