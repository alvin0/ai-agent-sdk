import { expect, it, vi } from 'vitest'
import { ModelError } from '../../packages/core/src/errors/model-error.ts'
import { createCoreSpan, snapshotObservationSpan } from '../../packages/core/src/observation/port.ts'

it('stops at the first invalid provider fact and preserves a thrown getter', () => {
  const seen: string[] = []
  const thrown = new Error('retry read')
  let status = 12
  const options = {
    get status() { seen.push('status'); return status },
    get providerRetryAfterMs(): never { seen.push('retry'); throw thrown },
    get requestId(): never { seen.push('request'); throw new Error('late read') },
  }
  expect(() => new ModelError('failure', 'X', options)).toThrow(/status/)
  expect(seen).toEqual(['status'])
  status = 429
  expect(() => new ModelError('failure', 'X', options)).toThrow(thrown)
  expect(seen).toEqual(['status', 'status', 'retry'])
})

it('draws again on zero without reacquiring the receiver and preserves the end receiver', () => {
  const seen: string[] = []
  let ordinal = 0
  const receiver = {
    get getRandomValues() {
      seen.push('get')
      return function(this: unknown, row: Uint8Array) {
        expect(this).toBe(receiver)
        seen.push(String(row.length))
        row.fill(ordinal++)
        return row
      }
    },
  }
  vi.stubGlobal('crypto', receiver)
  try {
    const span = createCoreSpan({ name: 'sdk.provider.attempt', runId: 'r', startedAt: 'start', monotonicMs: 0 })
    expect(seen).toEqual(['get', '16', '16', 'get', '8'])
    expect(span.correlation.traceId).toBe('01'.repeat(16))
    expect(span.correlation.spanId).toBe('02'.repeat(8))
    const original = { ...span, end(...args: Parameters<typeof span.end>) {
      expect(this).toBe(original)
      seen.push(...args.map(String))
    } }
    const captured = snapshotObservationSpan(original)
    expect(captured).toBeDefined()
    captured!.end('success', 'now', 3)
    expect(seen.slice(-3)).toEqual(['success', 'now', '3'])
  } finally {
    vi.unstubAllGlobals()
  }
})
