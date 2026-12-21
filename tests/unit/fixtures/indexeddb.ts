import type { IndexedDbObservationExporterOptions } from '@alvin0/ai-agent-sdk-observability-browser'

type Row = Record<string, unknown>
type Factory = NonNullable<IndexedDbObservationExporterOptions['indexedDB']>

interface Request {
  result: unknown
  onsuccess?: (event: { target: Request }) => void
}

export function inMemoryIndexedDb(): Factory {
  const notify = (request: Request) => queueMicrotask(() => request.onsuccess?.({ target: request }))
  const stores = new Map<string, Map<string, Row>>([
    ['events', new Map()], ['batches', new Map()], ['meta', new Map()],
  ])
  const database = {
    objectStoreNames: { contains: (name: string) => stores.has(name) },
    close() {},
    transaction() {
      let active = true
      let completion: ReturnType<typeof setTimeout> | undefined
      const txn = {
        error: undefined as unknown,
        oncomplete: undefined as (() => void) | undefined,
        onabort: undefined as (() => void) | undefined,
        abort() {
          if (!active) throw new Error('transaction finished')
          active = false
          clearTimeout(completion)
          txn.onabort?.()
        },
        objectStore(name: string) {
          const rows = stores.get(name)!
          const key = (row: Row) => JSON.stringify(
            name === 'events' ? [row.runId, row.sequence] : name === 'batches' ? row.batchId : row.key,
          )
          const write = (value: Row) => rows.set(key(value), structuredClone(value))
          return {
            get: (key: unknown) => request(() => structuredClone(rows.get(JSON.stringify(key)))),
            add: (value: Row) => request(() => write(value)),
            put: (value: Row) => request(() => write(value)),
            delete: (key: unknown) => request(() => rows.delete(JSON.stringify(key))),
            count: () => request(() => rows.size),
            index: (key: string) => ({
              get: (id: unknown) => request(() => structuredClone([...rows.values()].find(row => row[key] === id))),
              getAll: () => request(() => structuredClone([...rows.values()].sort((a, b) => Number(a.order) - Number(b.order)))),
              openCursor(priority: string) {
                const available = [...rows].filter(([, row]) => row.priority === priority)
                  .sort(([, left], [, right]) => Number(left.order) - Number(right.order))
                const cursor = request(() => null)
                const next = () => {
                  const row = available.shift()
                  cursor.result = row ? {
                    value: structuredClone(row[1]),
                    delete: () => request(() => rows.delete(row[0])),
                    continue() {
                      touch()
                      next()
                      notify(cursor)
                    },
                  } : null
                }
                next()
                return cursor
              },
            }),
          }
        },
      }
      function touch() {
        if (!active) throw new Error('IndexedDB request after transaction finished')
        clearTimeout(completion)
        completion = setTimeout(() => {
          active = false
          txn.oncomplete?.()
        }, 0)
      }
      function request(operation: () => unknown): Request {
        touch()
        const pending: Request = { result: operation() }
        notify(pending)
        return pending
      }
      return txn
    },
  }
  return {
    open() {
      const request: Request = { result: database }
      notify(request)
      return request
    },
  } as unknown as Factory
}
