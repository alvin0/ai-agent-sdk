import { expect, it } from 'vitest'
import { beginEmbeddingCallObservation } from '../../../packages/core/src/composition/embedding/observation.ts'
import { createCoreSpan } from '../../../packages/core/src/observation/port.ts'

// Recorded against 65bdc1d. The observer can change a later property read.
it('captures attempt fields on the correct side of each observer callback', async () => {
  const reads: string[] = []
  let origin = 'https://initial.example'
  const call = beginEmbeddingCallObservation({
    route: 'test', model: 'local', purpose: 'retrieval-query', itemCount: 1,
  }, {
    observation: {
      mode: 'operational',
      openSpan(input) {
        const span = createCoreSpan(input)
        if (input.name !== 'sdk.provider.attempt') return span
        reads.push('open')
        return { ...span, end() { reads.push('close') } }
      },
      capture(event) {
        if (event.name === 'sdk.provider.attempt') {
          reads.push(event.phase)
          if (event.phase === 'end') origin = 'https://changed.example'
        }
        return { eventId: event.eventId, status: 'accepted', durable: false, boundary: 'none' }
      },
    },
  })
  const start = call.context?.startProviderAttempt
  if (!start) throw new Error('missing attempt callback')
  const attempt = await start({
    get provider() { reads.push('provider'); return 'test' },
    get model() { reads.push('model'); return 'local' },
    get method() { reads.push('method'); return 'POST' },
    get origin() { reads.push('origin'); return origin },
  })
  const terminal = {
    get reported() {
      reads.push('reported')
      return new Proxy({ inputTokens: 2, outputTokens: 1 }, {
        get(target, key) {
          reads.push(String(key))
          if (key === 'cacheReadTokens') throw new Error('counter unavailable')
          return Reflect.get(target, key)
        },
      })
    },
    get status() { reads.push('status'); return 'success' as const },
    get dispatchState() { reads.push('dispatch'); return 'sent' as const },
    get providerRequestId() { reads.push('id'); return 'req' },
    get httpStatus() { reads.push('http'); return 200 },
  }
  Object.defineProperty(terminal, 'error', { get() { reads.push('error'); return undefined } })
  const report = attempt.end(terminal)
  expect(attempt.end(terminal)).toBe(report)
  expect(report).toMatchObject({ coverage: 'partial', origin, reported: { inputTokens: 2, outputTokens: 1 } })
  expect(origin).toBe('https://changed.example')
  expect(reads).toEqual([
    'open', 'provider', 'model', 'method', 'origin', 'start',
    'reported', 'inputTokens', 'outputTokens', 'totalTokens', 'cacheReadTokens', 'cacheWriteTokens', 'reasoningTokens',
    'dispatch', 'status', 'close', 'id', 'id', 'status', 'origin', 'dispatch', 'http', 'http', 'id', 'id', 'error',
    'end', 'status', 'dispatch', 'origin', 'http', 'http', 'id', 'id', 'error',
  ])
  call.end({ status: 'success', cacheHits: 0, providerAttempts: 1 })
})

it('reads each span parent separately and spreads the correlation at publication', () => {
  const reads: string[] = []
  const base = { name: 'sdk.embedding.call' as const, startedAt: '2026-01-02T03:04:05.000Z', monotonicMs: 0 }
  const first = createCoreSpan({ ...base, runId: 'first' }).correlation
  const second = createCoreSpan({ ...base, runId: 'second' }).correlation
  const key = Symbol('observer')
  const extra = {
    get conversationId() { reads.push('conversationId'); return 'conversation' },
    get [key]() { reads.push('symbol'); return 'value' },
  }
  const captured = createCoreSpan({
    ...base,
    get parent() { reads.push('parent'); return reads.length === 1 ? first : second },
    get runId() { reads.push('runId'); return 'child' },
    get correlation() { reads.push('correlation'); return extra },
  })
  expect(reads).toEqual(['parent', 'parent', 'runId', 'correlation', 'conversationId', 'symbol'])
  expect(captured.correlation.traceId).toBe(first.traceId)
  expect(captured.correlation.parentSpanId).toBe(second.spanId)
  expect(Reflect.get(captured.correlation, key)).toBe('value')
  expect(Object.isFrozen(captured.correlation)).toBe(true)
  expect(Object.isFrozen(captured)).toBe(true)
  expect(Object.isFrozen(extra)).toBe(false)
})
