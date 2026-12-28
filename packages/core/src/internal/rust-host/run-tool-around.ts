import { toolFlow } from "./tool-host-contract.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import type { ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { BodyReceipt, ToolFault } from "./run-protocol.ts"
import type { ToolDeadline } from "./run-tool-deadline.ts"
import { executionHost } from "./run-engine-tools.ts"

export type Answer = { kind: "returned"; result: ToolExecutionResult }

/** Run the callbacks around a tool body. Rust links them, and each gets an ordinary function to go on. */
export function runAround(
  indexes: readonly number[], context: ToolCallContext, policies: readonly ToolInterceptor[],
  errors: readonly unknown[], fault: (cause: unknown) => ToolFault, body: () => BodyReceipt | Promise<BodyReceipt>,
  deadline?: ToolDeadline, host = executionHost,
): Promise<Answer | ToolFault> {
  type Next = () => Promise<ToolExecutionResult>
  return toolFlow("around", {
    indexes, context, policies, errors, fault, body, deadline, host,
    wrapBody(invoke: Next) { return async () => invoke() },
    wrapLink(invoke: Next) { return () => invoke() },
    async observe(invoke: Next, accept: (value: ToolExecutionResult) => Answer, fail: (cause: unknown) => ToolFault) {
      try { return accept(await invoke()) }
      catch (error) { return fail(error) }
    },
  })
}
