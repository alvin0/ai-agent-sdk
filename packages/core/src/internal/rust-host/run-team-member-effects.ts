import { memberCallScope } from "./run-team-scopes.ts"
import { deferred } from "./executor.ts"

export const memberHost = {
  memberCallScope,
  memberKeys: (entries: Map<number, unknown>, cancel: (id: number, reason: unknown) => Promise<void>,
    reason: unknown) =>
    Array.from(entries.keys(), id => cancel(id, reason)),
  memberEntry(generation: number, previous: unknown, execute: unknown, timeoutMs: number | undefined,
    prepared: unknown) {
    const response = deferred<void>()
    void response.promise.catch(() => undefined)
    return { generation, previous, execute, cancellation: new AbortController(), response, timeoutMs, prepared }
  },
}
