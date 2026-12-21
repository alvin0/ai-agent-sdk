import { expect, it } from 'vitest'
import { ModelAdapter, ModelError, withRetry, type ModelInvocationContext, type StreamChunk } from '../../packages/core/src/index.ts'
import fixture from '../fixtures/parity/runtime/retry-adapter-glue.json'

it('replays prepared retry attempts and observers recorded from TypeScript', async () => {
  const events: StreamChunk[] = []
  const observed: unknown[] = []
  let attempts = 0
  let prepares = 0
  const context = { recordProviderRetry(retry: unknown) { observed.push(retry) } } as ModelInvocationContext

  class Adapter extends ModelAdapter {
    override async prepareCall(...[provider, model, signal, received]: Parameters<ModelAdapter['prepareCall']>) {
      expect(received).toBe(context)
      prepares++
      const descriptor = await this.resolveModel(provider, model, signal)
      const prepared = {
        model: descriptor,
        async *stream(...[options, invocation]: Parameters<ModelAdapter['stream']>): AsyncGenerator<StreamChunk> {
          expect(this).toBe(prepared)
          expect(invocation).toBe(context)
          if (++attempts === 1) throw new ModelError('try again', 'SERVER')
          yield { type: 'text-delta', index: 0, text: options.model }
          yield { type: 'finish', reason: { kind: 'stop' } }
        },
      }
      return prepared
    }

    async *stream(): AsyncGenerator<StreamChunk> { throw new Error('Unexpected unprepared dispatch') }
  }

  const adapter = withRetry(new Adapter(), {
    policy: { mode: 'normal', maxRetries: 1, backoff: { initialDelayMs: 1, jitterRatio: 0 } },
    onRetry({ provider, attempt, maxRetries, failure, delayMs }) {
      observed.push({ provider, attempt, maxRetries, code: failure.code, delayMs })
    },
  })
  const prepared = await adapter.prepareCall('route', 'sample', undefined, context)
  for await (const chunk of prepared.stream({ provider: 'route', model: 'sample', messages: [] })) events.push(chunk)
  expect({ prepares, attempts, observed, events }).toEqual(fixture)
})
