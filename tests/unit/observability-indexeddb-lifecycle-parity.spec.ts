import { expect, it, vi } from 'vitest'
import {
  IndexedDbObservationExporter, type IndexedDbObservationExporterOptions,
} from '@alvin0/ai-agent-sdk-observability-browser'
import type { ObservationEvent } from '@alvin0/ai-agent-sdk-core'
import { inMemoryIndexedDb } from './fixtures/indexeddb.ts'
import recording from '../fixtures/parity/observability-companions/indexeddb.json'
import transactions from '../fixtures/parity/observability-companions/indexeddb-transactions.json'
import eviction from '../fixtures/parity/observability-companions/indexeddb-eviction.json'
import fixture from '../fixtures/parity/observability-companions/indexeddb-lifecycle.json'

function controlled(calls: unknown[]) {
  const result = {
    objectStoreNames: { contains(name: string) { return ['events', 'batches', 'meta'].includes(name) } },
    close() { calls.push('close') },
  }
  const request: { result: typeof result; onsuccess?: () => void } = { result }
  const indexedDB = {
    open(name: string, version: number) {
      calls.push(['open', name, version])
      return request
    },
  } as unknown as NonNullable<IndexedDbObservationExporterOptions['indexedDB']>
  return { indexedDB, finish() { request.onsuccess?.() } }
}

it('replays IndexedDB readiness, cancellation identity, and shutdown while opening', async () => {
  const calls: unknown[] = []
  const first = controlled(calls)
  const exporter = new IndexedDbObservationExporter({ id: 'fixture', databaseName: 'fixture-db', indexedDB: first.indexedDB })
  const requested = exporter.ready()
  first.finish()
  await requested
  const controller = new AbortController()
  const reason = new Error('stop')
  controller.abort(reason)
  const result = exporter.export({ schemaVersion: 1, batchId: 'preabort', createdAt: '2026-12-05T00:00:00Z',
    events: [] }, controller.signal).catch(error => error)
  const sameAbort = await result === reason
  const signal = new AbortController().signal
  await exporter.shutdown(signal)
  await exporter.shutdown(signal)
  const second = controlled(calls)
  const early = new IndexedDbObservationExporter({ databaseName: 'late-db', indexedDB: second.indexedDB })
  const readiness = early.ready().catch((error: Error & { code: string }) => ({
    name: error.name, code: error.code, message: error.message,
  }))
  const stopped = early.shutdown(signal)
  second.finish()
  await stopped
  expect({ id: exporter.id, boundaries: exporter.supportedBoundaries,
    sameAbort, calls, early: await readiness }).toEqual(fixture)
})

it('replays staging, export, recovery, and acknowledgment through the IndexedDB exporter', async () => {
  const exporter = new IndexedDbObservationExporter({ indexedDB: inMemoryIndexedDb() })
  const event = recording.events[0] as unknown as ObservationEvent
  const signal = new AbortController().signal
  try {
    await exporter.ready()
    const stage = exporter.stage(event)
    const sameStage = exporter.stage(event) === stage
    await stage
    const result = await exporter.export({
      schemaVersion: 1, batchId: 'fixture', createdAt: recording.createdAt, events: [event],
    }, signal)
    const before = await exporter.stats()
    const pending = await exporter.pendingBatchIds()
    const recovered = await exporter.recoverEvents()
    const acknowledged = await exporter.acknowledgeBatch('fixture')
    const after = await exporter.stats()
    expect({ sameStage, result, before, pending, recovered, acknowledged, after }).toEqual(transactions)
  } finally {
    await exporter.shutdown(signal)
  }
})

it('replays cursor eviction and deletion of the emptied batch', async () => {
  const exporter = new IndexedDbObservationExporter({ indexedDB: inMemoryIndexedDb(), maxEvents: 1 })
  const events = recording.events as unknown as readonly ObservationEvent[]
  const signal = new AbortController().signal
  vi.stubGlobal('IDBKeyRange', { bound: ([priority]: [string]) => priority })
  try {
    await exporter.export({
      schemaVersion: 1, batchId: 'evicted', createdAt: recording.createdAt, events: [events[0]!],
    }, signal)
    await exporter.stage(events[1]!)
    const recovered = await exporter.recoverEvents()
    const batches = await exporter.pendingBatchIds()
    const stats = await exporter.stats()
    expect({ recovered, batches, stats }).toEqual(eviction)
  } finally {
    vi.unstubAllGlobals()
    await exporter.shutdown(signal)
  }
})
