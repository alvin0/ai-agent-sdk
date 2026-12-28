import { callable, chain, continuation, verifyResult } from "./run-tool-after.ts"
import { missing, toolContract, toolFlow } from "./tool-host-contract.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import type { ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { BodyReceipt, ToolFault } from "./run-protocol.ts"
import type { ToolDeadline } from "./run-tool-deadline.ts"
import { executionHost } from "./run-engine-tools.ts"

export type Answer = { kind: "returned"; result: ToolExecutionResult }

/** Run the callbacks around a tool body. A saved next can outlive the outer call. */
export function runAround(
  indexes: readonly number[], context: ToolCallContext, policies: readonly ToolInterceptor[],
  errors: readonly unknown[], fault: (cause: unknown) => ToolFault, body: () => BodyReceipt | Promise<BodyReceipt>,
  deadline?: ToolDeadline, host = executionHost,
): Promise<Answer | ToolFault> {
  let failureMeta: ToolExecutionResult["meta"]
  function settled(outcome: BodyReceipt): ToolExecutionResult {
    if (outcome.kind === "fault") throw errors[outcome.error]
    if (outcome.kind === "result" && outcome.result.unshared !== undefined) throw errors[outcome.result.unshared.error]
    const timed = outcome.kind === "timedOut"
    const result = continuation(toolFlow("bodyResult", JSON.stringify(timed ? deadline : outcome.result), timed))
    if (result.isError && result.meta !== undefined) {
      failureMeta = result.meta
      Reflect.deleteProperty(result, "meta")
    }
    return result
  }
  const first = chain(indexes, async () => {
    const pending = body()
    return pending instanceof Promise ? pending.then(settled) : settled(pending)
  }, (index, next) => {
    const policy = policies[index]
    const hook = policy?.around
    if (hook === undefined) missing("around")
    if (!callable(hook)) return () => {
      const call = hook.call
      if (!callable(call)) throw new TypeError(toolContract().callbacks.invalidAround)
      return Reflect.apply(call, hook, [policy, context, next]) as Promise<ToolExecutionResult>
    }
    const bound = hook.bind(policy, context)
    return () => bound(next)
  })
  async function observe(): Promise<Answer | ToolFault> {
    try {
      let result = await first()
      if (failureMeta !== undefined && result.isError && result.meta === undefined) {
        result = { ...result, meta: failureMeta }
      }
      verifyResult(host, result)
      return { kind: "returned", result }
    } catch (error) { return toolFlow("hookFault", { fault }, error) }
  }
  return observe()
}
