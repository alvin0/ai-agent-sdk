import { expect, it } from 'vitest'
import {
  BrowserObservationError, IndexedDbObservationExporter, type IndexedDbObservationExporterOptions,
} from '@alvin0/ai-agent-sdk-observability-browser'
import recording from '../fixtures/parity/observability-companions/indexeddb-open.json'

import utf16 from '../fixtures/parity/observability-companions/indexeddb-name-utf16.json'

it.each(recording)('replays IndexedDB open with $mode', async fixture => {
  const args: unknown[] = []
  const schema: unknown[] = []
  const stores = new Set<string>()
  let closes = 0
  type Event = { target: unknown; oldVersion?: number }
  const database = {
    close() { closes++ },
    objectStoreNames: { contains(name: string) { return stores.has(name) } },
    createObjectStore(name: string, options: unknown) {
      stores.add(name)
      const indexes: unknown[][] = []
      schema.push({ name, options, indexes })
      return { createIndex(...entry: unknown[]) { indexes.push(entry) } }
    },
    onversionchange: undefined as undefined | ((event: Event) => void),
  }
  const sentinel = new Error('IDB factory sentinel')
  const request = {
    result: database,
    onupgradeneeded: undefined as undefined | ((event: Event) => void),
    onsuccess: undefined as undefined | ((event: Event) => void),
    onblocked: undefined as undefined | ((event: Event) => void),
  }
  const factory = {
    open(...values: unknown[]) {
      args.push(...values)
      if (fixture.mode === 'throw') throw sentinel
      return request
    },
  } as unknown as NonNullable<IndexedDbObservationExporterOptions['indexedDB']>
  const exporter = new IndexedDbObservationExporter({
    indexedDB: factory, databaseName: 'queue', openTimeoutMs: fixture.mode === 'timeout' ? 1 : 100,
  })
  const readiness = exporter.ready()
  const outcome = readiness.then(() => 'ready', (error: unknown) => {
    if (error === sentinel) return 'same error'
    expect(error).toBeInstanceOf(BrowserObservationError)
    const { name, code, message } = error as BrowserObservationError
    return { name, code, message }
  })
  if (fixture.mode === 'ready') {
    request.onupgradeneeded?.({ target: request, oldVersion: 0 })
    request.onsuccess?.({ target: request })
    database.onversionchange?.({ target: database })
  } else if (fixture.mode === 'blocked') {
    request.onblocked?.({ target: request })
    request.onsuccess?.({ target: request })
  } else if (fixture.mode === 'timeout') {
    await outcome
    request.onsuccess?.({ target: request })
  }
  expect({ mode: fixture.mode, args, schema, closes, outcome: await outcome }).toEqual(fixture)
})

it('preserves UTF-16 code units through IndexedDB name validation', async () => {
  const calls: unknown[][] = []
  const request = {
    result: { objectStoreNames: { contains: () => true } },
    onsuccess: undefined as undefined | ((event: { target: unknown }) => void),
  }
  const indexedDB = {
    open(...args: unknown[]) { calls.push(args); return request },
  } as unknown as NonNullable<IndexedDbObservationExporterOptions['indexedDB']>
  const exporter = new IndexedDbObservationExporter({ indexedDB, databaseName: JSON.parse(utf16.inputJson) as string })
  request.onsuccess?.({ target: request })
  await exporter.ready()
  expect(calls).toEqual([[JSON.parse(utf16.nameJson), utf16.version]])
})
