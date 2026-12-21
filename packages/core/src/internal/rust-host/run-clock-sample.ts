import { runStamp } from "./run-engine-model.ts"

type Work = "person" | "tool"
type Change = { kind: "start"; slot: number; at: number; work: Work } | { kind: "end"; slot: number; at: number }
type WorkSample = { at: number; changes?: Change[] }

export function workStamp(enabled: boolean, changes?: Change[]): ReturnType<typeof runStamp> & { work?: WorkSample } {
  const stamp = runStamp()
  return enabled ? { ...stamp, work: changes === undefined ? { at: Date.now() } : { at: Date.now(), changes } } : stamp
}

export function runWorkClock() {
  let changes: Change[] = []
  return {
    sample() {
      const previous = changes
      changes = []
      return workStamp(true, previous.length === 0 ? undefined : previous)
    },
    change(slot: number, work: Work) {
      const at = Date.now()
      changes.push({ kind: "end", slot, at }, { kind: "start", slot, work, at })
    },
    measure<T>(slot: number, work: Work, invoke: () => T | Promise<T>): T | Promise<T> {
      changes.push({ kind: "start", slot, at: Date.now(), work })
      const end = () => { changes.push({ kind: "end", slot, at: Date.now() }) }
      try {
        const result = invoke()
        if (result instanceof Promise) return result.finally(end)
        end()
        return result
      } catch (error) {
        end()
        throw error
      }
    },
  }
}
