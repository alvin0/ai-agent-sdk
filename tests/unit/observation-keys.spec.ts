import { describe, expect, it } from 'vitest'
import {
  MAX_EVENT_BYTES, sanitizeObservationData, sanitizeObservationEvent, serializedEventBytes,
} from '../../packages/core/src/observation/privacy.ts'

const options = { content: 'none' as const, redactors: [], includeErrorStacks: false }

describe('observation key privacy', () => {
  it('keeps getter order, Unicode key normalization, and exact lowercased header matching', () => {
    const reads: string[] = []
    const makeGetter = (name: string, result: string) => ({
      enumerable: true,
      get() { reads.push(name); return result },
    })
    const headers = Object.defineProperties({}, {
      'User-Agent': makeGetter('safe header', 'fixture'),
      'User_Agent': makeGetter('unsafe header', 'hidden'),
      Authorization: makeGetter('auth header', 'hidden'),
    })
    const data = Object.defineProperties({ H_eaders: headers }, {
      'Api-Key': makeGetter('secret', 'hidden'),
      't.e.x.t': makeGetter('content', 'hidden'),
      'ordinary': makeGetter('ordinary', 'password\u202f=\u202fhidden'),
    })
    expect(sanitizeObservationData(data, options)).toEqual({
      'Api-Key': '[REDACTED]',
      ordinary: 'password=[REDACTED]',
      H_eaders: { 'User-Agent': 'fixture', 'User_Agent': '[REDACTED]', Authorization: '[REDACTED]' },
    })
    expect(reads).toEqual(['safe header', 'secret', 'content', 'ordinary'])
  })

  it('classifies the original overlong key before publishing its truncated name', () => {
    const key = 'x'.repeat(1024) + 'password'
    expect(sanitizeObservationData({ [key]: 'hidden' }, options)).toEqual({
      [key.slice(0, 128)]: '[REDACTED]', 'observability.truncated': true,
    })
  })

  it('keeps the UTF-8 byte budget, trimming keys in the original order', () => {
    const rows = Array.from({ length: 32 }, (_, index) => ['field' + index, '界'.repeat(2048)])
    const input = {
      schemaVersion: 1, eventId: '1'.repeat(32), sequence: 1,
      name: 'sdk.log', phase: 'point', priority: 'normal', occurredAt: '2026-01-01T00:00:00.000Z',
      monotonicMs: 0,
      resource: { sdkName: 'ai-agent-sdk', sdkVersion: '0.1.18', runtime: 'node' },
      correlation: { traceId: '1'.repeat(32), spanId: '1'.repeat(16), parentSpanId: null, runId: 'fixture' },
      data: Object.fromEntries(rows),
    }
    const event = sanitizeObservationEvent(input, options)
    expect(serializedEventBytes(event)).toBeLessThanOrEqual(MAX_EVENT_BYTES)
    expect(event.data['observability.truncated']).toBe(true)
    expect(Object.keys(event.data)).toEqual([
      ...Array.from({ length: 10 }, (_, i) => 'field' + i), 'observability.truncated',
    ])
  })
})
