import { DrainCode as drainCode, DrainFacts as Fact } from "./run-guard-limits.ts"
import type { Outcome } from "./run-tool-handles.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { settlesNow, settlesWithin } from "./run-host-wait.ts"
import { directTiming } from "./run-engine-model.ts"
import { stageTeardown } from "./run-settlement.ts"
import { resumeHost } from "./host-executor.ts"
import type { Effect } from "./run-protocol.ts"
import type { OpenRun } from "./run-effect-ports.ts"

type Stage = "execution" | "authorization" | "finalization"
type Action = "unsent" | "done" | "model" | "maintenance" | "continue" | "probe" | Stage
type Replies = PromiseSettledResult<unknown>[]
type Running = OpenRun & {
  first: Parameters<typeof directTiming>[0]
  lastRead: unknown
  unsent: ReturnType<typeof directTiming>
  marks: { abandoned: unknown; deafSlot: number | undefined }
  linger(effects: Effect[], replies?: unknown[]): Promise<unknown> | undefined
}
const plans = new Map<string, Action>()

function label(run: Running, effect: Effect) {
  const { slot, slots, call } = effect as { slot?: number; slots?: number[]; call?: { toolName: string } }
  if (call !== undefined) return call.toolName
  const names = run.leases.names
  return names.get((slots === undefined ? slot : slots[0])!) ?? Array.from(names.values()).at(-1)
}

function ignored(run: Running, effect: Effect, stage: Stage, slot?: number): never {
  const { leases } = run
  const name = slot === undefined ? label(run, effect) : leases.names.get(slot)
  leases.inFlightTools.clear()
  leases.started.clear()
  throw stageTeardown(run.teardown(), name!, stage, run.runSignal.reason)
}

function findPending(run: Running, effect: Effect, stage: Stage) {
  const entries = Array.from(run.leases.started.entries()).filter((entry): entry is [number, Promise<Outcome>] =>
    entry[1] instanceof Promise)
  function next(): Promise<never> {
    const row = entries.shift()
    if (!row) return ignored(run, effect, stage)
    return settlesNow(row[1]).then(ready => {
      if (ready) return next()
      run.marks.deafSlot = row[0]
      return ignored(run, effect, "execution", row[0])
    })
  }
  return next()
}

function brokerThrew(value: unknown, stage: Stage) {
  if (stage !== "authorization" || !Array.isArray(value)) return false
  for (const row of value as { value?: { kind: string } }[]) if (row.value?.kind === "failure") return true
  return false
}

function note(run: Running, rows: Replies, stage: Stage) {
  for (const row of rows) {
    const { value } = row as { value?: { review?: { kind?: string } } }
    if (value?.review?.kind === "throw" || brokerThrew(value, stage)) run.marks.threw = true
  }
  return rows
}

function openWork(run: Running, replies: unknown[]) {
  const { inFlightTools, started } = run.leases
  return [...replies, ...inFlightTools, ...started.values()].filter(value => value instanceof Promise)
}

function wait(run: Running, stage: Stage, effect: Effect, replies: unknown[]) {
  const open: unknown[] = openWork(run, replies)
  if (stage === "authorization" && run.policy) open.push(run.policy.port.close(run.runSignal.reason))
  if (!open.length) return
  const done = Promise.allSettled(open)
  function received(settled: boolean, nested: boolean): Promise<unknown> {
    const bits = (settled ? Fact.settled : 0) | (nested ? Fact.nested : 0)
      | (run.marks.abandoned !== undefined ? Fact.abandoned : 0)
    const decision = effectReceipt<number>("drainResult", bits)
    if (decision > drainCode.receipts) return resumeHost(settlesWithin(done, decision), value => received(value, false))
    if (decision === drainCode.probe) return findPending(run, effect, stage)
    if (decision === drainCode.abandoned) throw run.marks.abandoned
    return done.then(rows => note(run, rows, stage))
  }
  return resumeHost(settlesWithin(done, run.teardown()), result => received(result, !!run.leases.programs))
}

function outstanding(kind: string, started: boolean) {
  const key = Number(started) + kind
  let plan = plans.get(key)
  if (plan === undefined) {
    plan = effectReceipt<Action>("outstanding", kind, started)
    plans.set(key, plan)
  }
  return plan
}

function finish(run: Running, action: Exclude<Action, "continue">, effect: Effect, replies: unknown[]) {
  switch (action) {
    case "done": return
    case "unsent": {
      const first = run.first
      run.first = undefined
      run.unsent = directTiming(first)
      return
    }
    case "model": run.lastRead = replies[0]; return
    case "maintenance": {
      const pending = openWork(run, replies)
      return pending.length ? Promise.allSettled(pending) : undefined
    }
    case "probe": {
      if (run.policy?.port.close(run.runSignal.reason) === undefined) return
      return wait(run, "authorization", effect, replies)
    }
    default: return wait(run, action, effect, replies)
  }
}

export function bindLinger(owner: OpenRun) {
  const run = owner as Running
  run.lingerExecution = effect => wait(run, "execution", effect, [])
  run.linger = (effects, replies) => {
    for (const effect of effects) {
      const action = outstanding(effect.kind, replies !== undefined)
      if (action !== "continue") return finish(run, action, effect, replies ?? [])
    }
    return undefined
  }
}
