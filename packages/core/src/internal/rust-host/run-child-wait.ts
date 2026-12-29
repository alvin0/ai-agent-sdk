import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import type { ChildEffect } from "./run-child.ts"
import type { ToolFault } from "./run-protocol.ts"
import type { PolicyReceipt } from "./run-tool-policy.ts"
import type { settlesWithin } from "./run-host-wait.ts"
import type { stageTeardown } from "./run-settlement.ts"

type ChildState = {
  execution: AbortSignal
  shutdown: AbortController
  input: { teardownMs: number }
  settlesWithin: typeof settlesWithin
  stageTeardown: typeof stageTeardown
  policy?: { close(reason: unknown): Promise<PromiseSettledResult<PolicyReceipt>[]> | undefined }
  fault(error: unknown): ToolFault
  deaf?: Omit<ToolFault, "kind">
}

type Stage = ChildEffect["kind"]
type Late = { close: boolean; stage: string; review: boolean }

function race(pending: Promise<unknown>, signal: AbortSignal) {
  return new Promise<unknown>((resolve, reject) => {
    const dispose = () => signal.removeEventListener("abort", abort)
    const abort = () => { dispose(); reject(signal.reason ?? new Error("the program ended")) }
    if (signal.aborted) return abort()
    signal.addEventListener("abort", abort, { once: true })
    void pending.then(value => { dispose(); resolve(value) }, error => { dispose(); reject(error) })
  })
}

function completed(plan: Late, [step, chain]: [
  PromiseSettledResult<unknown>, PromiseSettledResult<PromiseSettledResult<PolicyReceipt>[] | undefined>,
]) {
  if (plan.review) return step.status === "fulfilled" ? step.value : undefined
  if (chain.status !== "fulfilled" || !chain.value) return
  const index = toolPolicy<number | null>("broker", { op: "late", failures: chain.value.map(
    row => row.status === "fulfilled" && row.value?.kind === "failure") })
  if (index === null) return
  const receipt = chain.value[index]
  if (receipt?.status === "fulfilled") return { kind: "authorized", replies: [receipt.value] }
  return undefined
}

function teardown(state: ChildState, name: string, plan: Late, reason: unknown) {
  const error = state.stageTeardown(state.input.teardownMs, name, plan.stage, reason)
  const { kind: _, ...thrown } = state.fault(error)
  state.deaf = thrown
}

export function awaitChild(source: object, name: string, stage: Stage, pending: Promise<unknown>) {
  const state = source as ChildState
  const signal = typeof AbortSignal.any === "function"
    ? AbortSignal.any([state.execution, state.shutdown.signal]) : state.shutdown.signal
  return race(pending, signal).catch(error => {
    if (!signal.aborted) throw error
    const ms = state.input.teardownMs
    const plan = toolPolicy<Late>("broker", { op: "child", stage })
    const chain = plan.close ? state.policy?.close(signal.reason) : undefined
    const work = Promise.allSettled([pending, chain] as const)
    return state.settlesWithin(work, ms).then(settled => {
      if (!settled) return teardown(state, name, plan, signal.reason)
      return work.then(results => completed(plan, results))
    })
  })
}
