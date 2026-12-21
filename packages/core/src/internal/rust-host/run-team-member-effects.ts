import { agentPolicy } from "./agent-policy.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { memberCallScope } from "./run-team-scopes.ts"
import { deferred } from "./executor.ts"

type ModelEffect = (signal: AbortSignal) => Promise<void>
type Entry = {
  generation: number
  previous?: Entry | undefined
  execute: ModelEffect | undefined
  cancellation: AbortController
  response: ReturnType<typeof deferred<void>>
  timeoutMs: number | undefined
}

export function teamMemberEffects() {
  // Each entry is a host capability and its result promise. Rust owns readiness and settlement.
  const effects = new Map<number, Entry>()

  function register(member: number, execute: ModelEffect, timeoutMs?: number, generation = queueBindings().firstGeneration): Promise<void> {
    const previous = effects.get(member)
    if (previous) agentPolicy("teamPortLease", { operation: "register", previous: previous.generation, generation })
    const response = deferred<void>()
    void response.promise.catch(() => undefined)
    const cancellation = new AbortController()
    effects.set(member, { generation, previous, execute, cancellation, response, timeoutMs })
    return response.promise
  }

  function ready(member: number): void {
    const entry = effects.get(member)
    const callback = entry?.execute
    if (!entry || !callback) {
      return agentPolicy<never>("teamPortLease", { operation: "ready", attached: entry !== undefined, started: true })
    }
    // Consume the one-shot capability named by the Rust ready publication.
    entry.execute = undefined
    void launch(member, entry, callback)
  }

  async function launch(member: number, entry: Entry, callback: ModelEffect) {
    const { response, cancellation } = entry
    if (entry.previous !== undefined) {
      try { await entry.previous.response.promise } catch { /* only the drain matters */ }
      entry.previous = undefined
    }
    let scope: ReturnType<typeof memberCallScope> | undefined
    try {
      if (cancellation.signal.aborted && !agentPolicy<boolean>("teamPortLaunch", cancellation.signal.aborted)) {
        return response.resolve(undefined)
      }
      scope = memberCallScope(cancellation, entry.timeoutMs)
      response.resolve(await callback(scope.signal))
    } catch (error) {
      response.reject(error)
    } finally {
      scope?.dispose()
      if (effects.get(member) === entry) effects.delete(member)
    }
  }

  async function cancel(member: number, reason?: unknown): Promise<void> {
    const entry = effects.get(member)
    if (!entry) return
    const chain: Entry[] = []
    for (let current: Entry | undefined = entry; current !== undefined; current = current.previous) chain.push(current)
    const release = agentPolicy<number[]>("teamPortCancel", chain.map(current => current.execute === undefined))
    for (const current of chain) current.cancellation.abort(reason)
    for (const index of release) {
      const current = chain[index]!
      current.response.resolve(undefined)
      if (effects.get(member) === current) effects.delete(member)
    }
    const pending = chain.map(current => current.response.promise)
    await Promise.allSettled(pending)
  }

  async function dispose(reason?: unknown): Promise<void> {
    await Promise.all(Array.from(effects.keys(), member => cancel(member, reason)))
  }

  const scope = (member: number): AbortSignal | undefined => effects.get(member)?.cancellation.signal
  return { register, ready, cancel, dispose, scope }
}
