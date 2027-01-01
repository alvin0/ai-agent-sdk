import type { ToolTimeout } from "./run-protocol.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { runPipelineTimer } from "./run-pipeline-timer.ts"

export interface ToolDeadline {
  milliseconds: number
  pipeline?: true
  unref?: true
}

export type ToolDeadlineResult<Value> = { kind: "result"; result: Value } | ToolTimeout

/** The engine supplies the deadline. The host only arms a real timer and cancels the callback. */
export function runToolDeadline<Value>(
  parent: AbortSignal, deadline: ToolDeadline, name: string, teardown: number,
  invoke: (signal: AbortSignal, expired: () => boolean, wait: (waiting: boolean) => void) => Value | Promise<Value>,
  author?: { prepared: object; host: object },
): ToolDeadlineResult<Value> | Promise<ToolDeadlineResult<Value>> {
  const timer = runPipelineTimer(deadline.milliseconds, parent, name, teardown, deadline)
  return toolFlow("deadline", timer, (signal: AbortSignal) => invoke(signal, timer.expired, timer.wait), author)
}
