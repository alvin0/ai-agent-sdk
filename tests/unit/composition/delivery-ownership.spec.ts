import { describe, expect, it } from 'vitest'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { DeliveryDataError } from '../../../packages/core/src/composition/delivery/data.ts'
import { prepareDeliveryEvent, preparedEventBytes, reusablePreparedEventBytes } from '../../../packages/core/src/composition/delivery/event.ts'
import { sanitizeObservationEvent } from '../../../packages/core/src/observation/privacy.ts'
import { createTraceIndex } from '../../../packages/core/src/agent/trace/trace-index.ts'
import { AbortRace } from '../../../packages/core/src/stream/abort-race.ts'
import { StreamAbortError } from '../../../packages/core/src/agent/loop/turn/cancellation.ts'
import { event } from './delivery-fixtures.ts'

describe('delivery and stream ownership', () => {
  it('reads the source exactly as the original single sanitizer call, with no reads on reuse', () => {
    const resource = createRuntimeResource(undefined, createRuntimePlatform())
    const reads: string[] = []
    function record<T extends object>(label: string, target: T): T {
      return new Proxy(target, {
        get(object, key, receiver) {
          reads.push(label + String(key))
          return Reflect.get(object, key, receiver)
        },
      })
    }
    const source = event()
    const input = record('event.', { ...source, correlation: record('correlation.', source.correlation),
      data: record('data.', { status: 'success' }) })
    const safe = sanitizeObservationEvent(input, { content: 'none', redactors: [], includeErrorStacks: false })
    const expected = reads.splice(0)
    expect(expected.length).toBeGreaterThan(0)
    const result = prepareDeliveryEvent(input, resource)
    expect(reads.splice(0)).toEqual(expected)
    expect(JSON.stringify(result)).toBe(JSON.stringify({ ...safe, resource }))
    expect(prepareDeliveryEvent(result, resource, 'none')).toBe(result)
    expect(Object.isFrozen(result)).toBe(true)
    expect(reusablePreparedEventBytes(result)).toBe(new TextEncoder().encode(JSON.stringify(result)).length)
    expect(preparedEventBytes(result)).toBe(reusablePreparedEventBytes(result))
    expect(reads).toEqual([])
    expect(reusablePreparedEventBytes(input)).toBeUndefined()
    expect(() => preparedEventBytes(input)).toThrow(DeliveryDataError)
    expect(() => prepareDeliveryEvent(input, resource, null as never)).toThrow(DeliveryDataError)
    expect(() => prepareDeliveryEvent(input, { ...resource })).toThrow(DeliveryDataError)
    expect(reads).toEqual([])
  })

  it('resolves opaque ids without coercion and keeps null roots distinct from previously opened null ids', () => {
    const trace = createTraceIndex()
    const reads: PropertyKey[] = []
    const id = new Proxy({}, { get(_, key) { reads.push(key); throw Error() } }) as never
    try {
      expect(trace.open(null as never, null)).toBe(0)
      expect(trace.open(id, null)).toBe(0)
      expect(trace.open(id, id)).toBe(3)
      for (const key of ['', '\0', '\0#0', '\ud800', 'x'.repeat(200)]) expect(trace.open(key as never, id)).toBe(3)
      expect(trace.latest('' as never)).toBe(4)
      expect(trace.latest('\0' as never)).toBe(5)
      expect(trace.latest(id)).toBe(3)
      expect(reads).toEqual([])
    } finally { trace.free?.() }
  })

  it('keeps abort reason identity and observes reason once per rejection', async () => {
    const reads: string[] = []
    const cause = {}
    const signal = {
      get aborted() { reads.push('aborted'); return true },
      get reason() { reads.push('reason'); return cause },
    } as AbortSignal
    await expect(new AbortRace(signal).next(Promise.resolve())).rejects.toBe(cause)
    expect(reads).toEqual(['aborted', 'reason'])
    await expect(new AbortRace(AbortSignal.abort(null)).next(Promise.resolve())).rejects.toThrow('operation aborted')
    expect(new StreamAbortError(cause)).toMatchObject({ cause, name: 'StreamAbortError', message: 'model stream was aborted' })
  })
})
