import { runPipelineTimer } from "./run-pipeline-timer.ts"

export interface ToolDeadline {
  milliseconds: number
  pipeline?: true
}

export type ToolDeadlineResult<Value> = { kind: "result"; result: Value } | { kind: "timedOut" }

/** The engine supplies the deadline. The host only arms a real timer and cancels the callback. */
export function runToolDeadline<Value>(
  parent: AbortSignal, deadline: ToolDeadline, name: string, teardown: number,
  invoke: (signal: AbortSignal, expired: () => boolean, wait: (waiting: boolean) => void) => Value | Promise<Value>,
): ToolDeadlineResult<Value> | Promise<ToolDeadlineResult<Value>> {
  const timer = runPipelineTimer(deadline.milliseconds, parent, name, teardown, deadline)
  const complete = (reply: Awaited<ReturnType<typeof timer.read<Value>>>): ToolDeadlineResult<Value> =>
    reply.kind === "expired" ? { kind: "timedOut" } : { kind: "result", result: reply.value }
  let asynchronous = false
  try {
    const pending = timer.read(signal => invoke(signal, timer.expired, timer.wait))
    if (pending instanceof Promise) {
      asynchronous = true
      return pending.then(complete).finally(timer.dispose)
    }
    return complete(pending)
  } finally {
    // Only asynchronous readers transfer ownership of the deadline.
    if (!asynchronous) timer.dispose()
  }
}
