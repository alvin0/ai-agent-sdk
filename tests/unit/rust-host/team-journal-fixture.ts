import { defineMemoryStore, type MemoryBinding, type MemoryLoadResult } from "../../../packages/core/src/memory"
import { gate } from "./team-script-fixture"

export type Fault = "load" | "save" | "hang-load" | "hang-save" | "stale"
export function teamJournal(fault?: Fault) {
  const rows = new Map<string, MemoryLoadResult>()
  const calls: unknown[] = []
  const entered = gate()
  let aborted = false
  function stall(signal: AbortSignal): Promise<never> {
    signal.addEventListener("abort", () => { aborted = true })
    entered.open()
    return new Promise(() => {})
  }
  const store = defineMemoryStore({
    id: "shared",
    async load(key, { signal }) {
      calls.push(["load", key])
      if (fault === "load") throw new Error("offline")
      if (fault === "hang-load") return stall(signal)
      return rows.get(key)
    },
    async commit({ key, expectedRevision, snapshot }, { signal }) {
      calls.push(["commit", key, expectedRevision])
      if (fault === "save") throw new Error("offline")
      if (fault === "hang-save") return stall(signal)
      if ((rows.get(key)?.revision ?? null) !== expectedRevision) throw new Error("conflict")
      if (fault === "stale" && expectedRevision !== null) return { revision: expectedRevision }
      const revision = String(calls.length)
      rows.set(key, { revision, snapshot })
      return { revision }
    },
  })

  function binding(requirement: MemoryBinding["requirement"] = "required"): MemoryBinding {
    return { bindingId: "facts", scope: { kind: "team", namespace: "tenant" }, store, requirement }
  }
  return { binding, entered, calls, aborted: () => aborted }
}
