import { expect, it, vi } from 'vitest'
import { ModelAdapter, ModelError } from '../../packages/core/src/index.ts'
import { resolveRetryPolicy, type RetryPolicyConfig } from '../../packages/core/src/contract/retry-policy.ts'
import { streamAdapter } from '../../packages/core/src/runtime/model-stream.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'
import { pluginTrace } from '../helpers/runtime-plugin-trace.ts'
import retry from '../fixtures/parity/runtime/retry-config.json' with { type: 'json' }
import plugins from '../fixtures/parity/runtime/plugins.json' with { type: 'json' }
import raw from '../fixtures/parity/runtime/raw-adapter.json' with { type: 'json' }

it.each(retry)('replays retry policy configuration %#', ({ config, result, error }) => {
  const resolve = () => resolveRetryPolicy(config as RetryPolicyConfig | undefined, 'policy')
  if (error !== undefined) expect(resolve).toThrow(new Error(error))
  else {
    const value = resolve()
    expect(value).toEqual(result)
    expect(Object.isFrozen(value)).toBe(true)
    if (value.mode === 'normal') expect(Object.isFrozen(value.retryableCodes)).toBe(true)
  }
})

it('keeps retry configuration accessor order and rethrows by identity', () => {
  const thrown = { reason: Symbol() }
  const reads: string[] = []
  const config: RetryPolicyConfig = {
    get mode(): 'normal' { reads.push('mode'); return 'normal' },
    get maxRetries() { reads.push('maxRetries'); return -1 },
    get retryableCodes(): readonly string[] { reads.push('retryableCodes'); throw thrown },
    get backoff() { reads.push('backoff'); return {} },
  }
  let caught: unknown
  try { resolveRetryPolicy(config, 'policy') } catch (error) { caught = error }
  expect(caught).toBe(thrown)
  expect(reads).toEqual(['mode', 'maxRetries', 'retryableCodes'])
})

it.each(plugins)('replays plugin transaction $kind', ({ kind, trace }) => {
  expect(pluginTrace(kind)).toEqual(trace)
})

it.each(raw)('replays raw adapter lifecycle $mode', async ({ mode, trace }) => {
  const seen: unknown[] = []
  let read = false
  const chunk = { type: 'text-delta', index: 0, text: 'one' } as const
  class Adapter extends ModelAdapter {
    override stream(): AsyncIterable<StreamChunk> {
      return { [Symbol.asyncIterator]: () => ({
        async next() {
          seen.push('next')
          if (mode === 'next-error' || mode === 'next-aborted') {
            throw new ModelError('adapter failed', mode === 'next-aborted' ? 'ABORTED' : 'SERVER')
          }
          if (read) return { done: true, value: undefined }
          read = true
          return { done: false, value: chunk }
        },
        async return() {
          seen.push('return')
          if (mode === 'return-rejects') throw new Error('close rejected')
          if (mode === 'return-timeout') await new Promise(() => {})
          return { done: true, value: undefined }
        },
      }) }
    }
  }
  const config = { provider: 'route', model: 'model' }
  const adapter = new Adapter()
  const registration = {
    adapter, provider: { id: config.provider, name: 'Route' }, retryPolicy: resolveRetryPolicy(undefined, 'policy'),
  }
  if (mode === 'return-timeout') vi.useFakeTimers()
  try {
    const generator = streamAdapter({
      options: { ...config, messages: [] },
      context: {},
      defaults: {}, maxCatalogBytes: 10_000, onDispatch() {},
      registration: () => registration, registeredAdapter: () => adapter,
    })
    try {
      const first = await generator.next()
      seen.push(first.value)
      if (mode.startsWith('return')) {
        expect(first.value).toBe(chunk)
        const close = generator.return(undefined)
        if (mode === 'return-timeout') {
          void close.catch(() => undefined)
          await vi.advanceTimersByTimeAsync(30_000)
        }
        await close
      } else await generator.next()
    } catch (error) {
      const { code, message } = error as ModelError
      seen.push({ code, message })
    }
    expect(seen).toEqual(trace)
  } finally {
    if (mode === 'return-timeout') vi.useRealTimers()
  }
})
