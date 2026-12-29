import { expect, it } from 'vitest'
import { createCoreSpan, snapshotObservationSpan, validateCaptureReceipt } from
  '../../../packages/core/src/observation/port.ts'

it('stops after the required identity on a malformed backend span', () => {
  const seen: PropertyKey[] = []
  const fields = new Proxy({}, { get(_, key) { seen.push(key); return null } })
  const raw = { correlation: fields, get traceparent() { seen.push('header'); return '' } }
  expect(snapshotObservationSpan(raw)).toBeUndefined()
  expect(seen).toEqual(['traceId', 'spanId', 'parentSpanId', 'runId'])
})

it('detaches a span and calls the originally captured method with its receiver', () => {
  const seen: unknown[] = []
  const source = createCoreSpan({
    name: 'sdk.model.call', runId: 'run', startedAt: '2026-02-10T10:00:00.000Z', monotonicMs: 2,
  })
  const raw = { ...source, correlation: { ...source.correlation, modelCallId: 'call' },
    end(...args: unknown[]) { seen.push(this, ...args) } }
  const saved = snapshotObservationSpan(raw)!
  raw.correlation.modelCallId = 'edited'
  raw.end = () => { throw new Error('replacement') }
  saved.end('success', 'later', 9)
  expect(seen).toEqual([raw, 'success', 'later', 9])
  expect(saved.correlation.modelCallId).toEqual('call')
  expect(Object.isFrozen(saved)).toBe(true)
  expect(Object.isFrozen(saved.correlation)).toBe(true)
})

it('captures receipt facts in order before checking them and contains a throwing getter', () => {
  const seen: PropertyKey[] = []
  const input = new Proxy({}, { get(_, key) {
    seen.push(key)
    if (key === 'reason') throw new Error('backend')
    return {}
  } })
  expect(() => validateCaptureReceipt(input, 'other')).toThrowError(
    new TypeError('observation receipt properties could not be read'))
  expect(seen).toEqual(['eventId', 'status', 'durable', 'boundary', 'reason'])
})
