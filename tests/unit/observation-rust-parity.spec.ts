import { describe, expect, it } from 'vitest'
import {
  addUsageCounters, classifyUsageCoverage, validateUsageCounters,
  safeErrorRecord, validateCaptureReceipt, type AttemptUsageReport, type ObservationEvent,
} from '../../packages/core/src/observation/index.ts'
import { sanitizeObservationEvent, serializedEventBytes } from '../../packages/core/src/observation/privacy.ts'
import { createTraceIndex } from '../../packages/core/src/agent/trace/trace-index.ts'
import {
  MemoryObservationExporter, TestObservationExporter, projectLog, projectMetrics, projectTrace,
  type ObservationBatch,
} from '../../packages/core/src/observability/index.ts'
import { observationAsyncEffect, observationEffect } from '../../packages/core/src/internal/rust-host/observation.ts'
import core from '../fixtures/parity/observation/core.json'
import delivery from '../fixtures/parity/observation/delivery.json'

describe('TypeScript observation recordings', () => {
  it.each(core.events)('sanitizes and projects $input.name with $options.content content', row => {
    const result = sanitizeObservationEvent(row.input, {
      ...row.options, content: row.options.content as 'none' | 'metadata' | 'redacted',
    })
    expect(result).toEqual(row.expected)
    expect(serializedEventBytes(result)).toBe(row.bytes)
    expect(projectTrace(result) ?? null).toEqual(row.trace)
    expect(projectLog(result) ?? null).toEqual(row.log)
    expect(projectMetrics(result)).toEqual(row.metrics)
  })

  it.each(core.receipts)('validates $input.status receipts', row => {
    if ('error' in row) expect(() => validateCaptureReceipt(row.input, row.eventId)).toThrow(row.error)
    else expect(validateCaptureReceipt(row.input, row.eventId)).toEqual(row.expected)
  })

  it.each(core.errors)('shapes safe error records', row => {
    expect(safeErrorRecord(row.input)).toEqual(row.expected)
  })

  it('replays normalization and coverage', () => {
    for (const row of core.usage) expect(validateUsageCounters(row.input, true)).toEqual(row.expected)
    for (const row of core.coverage) expect(classifyUsageCoverage(row.input as AttemptUsageReport[])).toBe(row.expected)
    expect(addUsageCounters([core.usage[0]!.expected.reported]).counters).toEqual(core.usage[0]!.expected.reported)
  })

  it('indexes duplicate, missing, and self edges in arrival order', () => {
    const index = createTraceIndex()
    try {
      for (const row of delivery.index) {
        const [operation, id, parent] = row.input
        const spanId = id as ObservationEvent['correlation']['spanId']
        expect(operation === 'open' ? index.open(spanId, parent as typeof spanId) : index.latest(spanId))
          .toBe(row.expected)
      }
    } finally { index.free?.() }
  })

  it('replays exporter state and acknowledgments', async () => {
    const batch: ObservationBatch = { ...delivery.batch, schemaVersion: 1 }
    const signal = new AbortController().signal
    expect(await new MemoryObservationExporter('fixture').export(batch, signal)).toEqual(delivery.memory)
    const exporter = new TestObservationExporter({ id: 'fixture', failExports: 1, retryable: false, rejectAck: true })
    for (const row of delivery.exports) {
      if ('error' in row) await expect(exporter.export(batch, signal)).rejects.toThrow(row.error)
      else expect(await exporter.export(batch, signal)).toEqual(row.ack)
    }
  })

  it('rehydrates the original thrown value in synchronous and asynchronous effects', async () => {
    expect.assertions(2)
    const thrown = { fixture: 'same object' }
    const raise = () => { throw thrown }
    try { observationEffect('processor', raise) } catch (error) { expect(error).toBe(thrown) }
    await expect(observationAsyncEffect('export', raise)).rejects.toBe(thrown)
  })
})

it('collects events without looking up bind on the iterator method', async () => {
  for (const detached of [false, true]) {
    const events: ObservationEvent[] = []
    const receivers: unknown[] = []
    function iterator(this: unknown) {
      receivers.push(this)
      return [][Symbol.iterator]()
    }
    if (detached) Object.setPrototypeOf(iterator, null)
    else Object.defineProperty(iterator, 'bind', { get() { throw new Error('unexpected bind read') } })
    Object.defineProperty(events, Symbol.iterator, { value: iterator })
    const batch: ObservationBatch = { ...delivery.batch, schemaVersion: 1, events }
    const exporter = new MemoryObservationExporter('fixture')
    await exporter.export(batch, new AbortController().signal)
    expect(receivers).toHaveLength(1)
    expect(receivers[0]).toBe(events)
  }
})
