import { memberCallScope } from "./run-team-scopes.ts"
import { deferred } from "./executor.ts"

export const memberHost = {
  memberCallScope,
  storeWorker(slots: Map<number, unknown>, id: number, worker: unknown, transport: unknown,
    timeoutMs: number | undefined, pending: Promise<void>) {
    slots.set(id, { worker, transport, timeoutMs, pending })
  },
  async workerReady(setup: Promise<unknown>, turns: number) {
    const worker = await setup
    for (let i = 0; i < turns; i++) await Promise.resolve()
    return worker
  },
  memberKeys: (entries: Map<number, unknown>, cancel: (id: number, reason: unknown) => Promise<void>,
    reason: unknown) =>
    Array.from(entries.keys(), id => cancel(id, reason)),
  memberEntry(generation: number, previous: unknown, execute: unknown, timeoutMs: number | undefined,
    prepared: unknown, entries: Map<number, unknown>, id: number) {
    const response = deferred<void>()
    void response.promise.catch(() => undefined)
    entries.set(id, { generation, previous, execute, cancellation: new AbortController(),
      response, timeoutMs, prepared })
    return response.promise
  },
}
