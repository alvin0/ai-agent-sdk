import { expect, it } from 'vitest'
import {
  ModelAdapter, ModelError, ModelRegistry, withRetry, withFailover,
  type GenerateOptions, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import fixture from '../fixtures/parity/runtime/generation.json' with { type: 'json' }

it('replays model requests, provisional updates, retry delays and failover', async () => {
  const requests: unknown[] = []
  const retries: unknown[] = []
  const switches: unknown[] = []
  const chunks: StreamChunk[] = []
  let count = 0
  class Primary extends ModelAdapter {
    async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push({ provider: options.provider, model: options.model, messages: options.messages })
      yield { type: 'usage-progress', usage: { inputTokens: 3 } }
      yield { type: 'reasoning-delta', index: 0, text: 'discarded' }
      if (++count === 1) throw new ModelError('try again', 'SERVER')
      throw new ModelError('credentials rejected', 'AUTH')
    }
  }
  class Secondary extends ModelAdapter {
    async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push({ provider: options.provider, model: options.model, messages: options.messages })
      yield { type: 'text-delta', index: 0, text: 'recovered' }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const primary = withRetry(new Primary(), {
    bufferReasoningPrefix: true,
    policy: { mode: 'normal', maxRetries: 1, backoff: { initialDelayMs: 1, jitterRatio: 0 } },
    random: () => 0.5,
    onRetry: ({ attempt, delayMs, failure }) => retries.push({ attempt, delayMs, code: failure.code }),
  })
  const adapter = withFailover([
    { adapter: primary, provider: 'first' },
    { adapter: new Secondary(), provider: 'second', model: 'alternate' },
  ], {
    now: () => 0,
    onFailover: ({ from, to, cooldownMs }) => switches.push({ from, to, cooldownMs }),
  })
  const registry = new ModelRegistry()
  registry.registerAdapter(['route'], adapter)
  const prepared = await registry.prepareCall({ provider: 'route', model: 'sample' })
  const call = prepared.stream({ ...prepared.config, messages: [] })
  for await (const chunk of call) chunks.push(chunk)
  expect((await call.report).status).toBe('success')
  expect({ requests, retries, switches, chunks }).toEqual(fixture)
})

it('preserves a middleware exception by identity and settles its report', async () => {
  const registry = new ModelRegistry()
  const thrown = { diagnostic: Symbol('middleware') }
  registry.use(() => { throw thrown })
  const call = registry.stream({ provider: 'route', model: 'sample', messages: [] })
  await expect(call[Symbol.asyncIterator]().next()).rejects.toBe(thrown)
  expect((await call.report).status).toBe('error')
})
