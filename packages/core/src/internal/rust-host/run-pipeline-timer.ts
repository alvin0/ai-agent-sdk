import type { OpenRun, Action, Reply } from "./run-effect-ports.ts"
import type { Completion } from "./run-protocol.ts"
import { activeTimer } from "./run-active-timer.ts"
import { waitForSettlement } from "../../async/index.ts"
import { stageTeardown, bodyTeardown } from "./run-settlement.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { deferred } from "./executor.ts"
import { runAbortScope } from "./run-abort-scope.ts"

type Result<T> = { kind: "settled"; value: T } | { kind: "expired" }

/** Hold one actual deadline across the callbacks in an admitted tool pipeline. */
export function runPipelineTimer(
  milliseconds: number, parent: AbortSignal, toolName: string, teardownMs: number,
  body?: { pipeline?: true; unref?: true },
) {
  const controller = new AbortController()
  const scope = runAbortScope(controller, parent)
  const wake = deferred<void>()
  const { signal } = scope
  let reason: Error | undefined
  const expired = () => reason !== undefined && signal.reason === reason
  // A carried exclusive call may wait behind a parallel group before it owns any time.
  let timer: ReturnType<typeof activeTimer> | undefined
  function fire() {
    const plan = toolPolicy<{ kind: string; message: string } | null>("pipeline",
      { op: "arm", parent: parent.aborted, ms: String(milliseconds), body: body !== undefined && !body.pipeline })
    if (!plan) return
    reason = plan.kind === "Error" ? new Error(plan.message) : new DOMException(plan.message, plan.kind)
    controller.abort(reason)
    wake.resolve()
  }
  function disarm() { timer?.dispose() }
  parent.addEventListener("abort", disarm, { once: true })
  async function finish(cleanup: Promise<unknown>, stage: string): Promise<Result<never>> {
    const settled = await waitForSettlement(cleanup, teardownMs)
    const plan = toolPolicy<string>("pipeline", { op: "finish", settled, body: body !== undefined && !body.pipeline })
    if (plan === "body") throw bodyTeardown(teardownMs, reason)
    if (plan === "stage") throw stageTeardown(teardownMs, toolName, stage, reason)
    return { kind: "expired" }
  }
  async function race<T>(task: Promise<T>, hold: Hold, stage: string): Promise<Result<T>> {
    const result = task.then(value => ({ value }), (error: unknown) => ({ error }))
    const first = await Promise.race([result, wake.promise])
    const action = toolPolicy<string>("pipeline", { op: "race", own: expired(), wake: first === undefined,
      rejected: !!first && "error" in first })
    if (action === "wait") return finish(hold?.(reason) ?? task, stage)
    if (action === "throw") throw (first as { error: unknown }).error
    return { kind: "settled", value: (first as { value: T }).value }
  }
  return {
    signal, expired, wait: (waiting: boolean) => timer?.wait(waiting),
    read<T>(invoke: (signal: AbortSignal) => T | Promise<T>, hold?: Hold,
      stage = "execution"): Result<T> | Promise<Result<T>> {
      timer ??= activeTimer(milliseconds, fire, body?.unref)
      if (toolPolicy<string>("pipeline", { op: "read", own: expired() }) === "expire") {
        const task = hold?.(reason)
        return task === undefined ? { kind: "expired" } : finish(task, stage)
      }
      const value = invoke(signal)
      return value instanceof Promise ? race(value, hold, stage) : { kind: "settled", value }
    },
    dispose() { disarm(); parent.removeEventListener("abort", disarm); scope.dispose() },
  }
}
type Hold = ((reason: unknown) => Promise<unknown> | undefined) | undefined

export function toolWave<T>(
  run: OpenRun, effect: Action<"toolAfter" | "toolPolicy">, invoke: () => T | Promise<T>,
  accept: (reply: T) => Completion, failed: (cause: unknown) => Completion, hold?: Hold,
): Reply {
  const { id, slot } = effect
  const { leases } = run
  const timer = leases.timers.get(slot)
  if (!timer || ("cut" in effect && effect.cut)) {
    const task = invoke()
    return task instanceof Promise ? task.then(accept) : accept(task)
  }
  const review = effect.kind === "toolAfter"
  const pending = timer.read(invoke, hold, review ? "finalization" : "authorization")
  function answered(reply: Result<T>): Completion {
    const plan = toolPolicy<string>("pipeline", { op: "wave", settled: reply.kind === "settled", review })
    if (plan !== "retain") leases.retireTimer(slot)
    if (plan === "expirePolicy") leases.forget(slot)
    return reply.kind === "expired" ? { kind: "toolDeadline", id } : accept(reply.value)
  }
  return pending instanceof Promise ? pending.then(answered, failed) : answered(pending)
}
