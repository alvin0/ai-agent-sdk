import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { markValidatedControl } from "../../agent/tool/generated-control.ts"
import type { ToolFault } from "./run-protocol.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { clarificationSchema } from "./run-engine-schema.ts"
import type { UserInputBroker, UserInputRequest, UserInputResponse } from "../../agent/mode/user-input.ts"
import { timedScope } from "./run-abort-scope.ts"

type RequestId = UserInputRequest["requestId"]
type Answered =
  | { kind: "answered"; requestId: RequestId; response: UserInputResponse }
  | { kind: "unanswered" | "aborted"; requestId: RequestId }


export type UserInputReceipt = Answered | { kind: "failed"; requestId: RequestId; thrown: Omit<ToolFault, "kind"> }
type Result = Answered | { kind: "failed"; requestId: RequestId; cause: unknown }

export function answerQuestion(answer: Result, fault: (cause: unknown) => ToolFault): UserInputReceipt {
  if (answer.kind !== "failed") return answer
  const { kind, requestId, cause } = answer
  const { kind: _, ...thrown } = fault(cause)
  return { kind, requestId, thrown }
}

export function questionTool(interactive: boolean, broker: UserInputBroker | undefined) {
  if (broker === undefined) return undefined
  const schema = clarificationSchema(interactive)
  const control = toolFlow<ToolDefinition>("controlTool", schema.name)
  return markValidatedControl({ ...schema, ...control, awaitsPerson: true })
}

type Reply = "open" | "throw" | "abort" | "reject" | "value"
type Answer = Result["kind"] | "dispatch"

function plan(reply: Reply, stopped: boolean, parent: boolean, cancelled: boolean) {
  return toolPolicy<Answer>("broker", { op: "question", reply, stopped, parent, cancelled })
}

function receive(requestId: RequestId, signal: AbortSignal, parent: AbortSignal) {
  return (reply: Reply, value?: unknown): Result => {
    const stopped = reply !== "throw" && signal.aborted
    const kind = plan(reply, stopped, stopped && parent.aborted, value === "abort")
    if (kind === "answered") return { kind, requestId, response: value as UserInputResponse }
    if (kind === "failed") return { kind, requestId, cause: value }
    if (kind === "dispatch") throw new Error("Unexpected question receipt")
    return { kind, requestId }
  }
}

/** Use the public broker directly. The Rust run retains its request and validates the receipt. */
export async function runUserInputEffect(
  broker: UserInputBroker, request: UserInputRequest, timeoutMs: number | undefined, parent: AbortSignal,
): Promise<Result> {
  const requestId = request.requestId
  const stopped = parent.aborted
  if (plan("open", stopped, stopped, false) !== "dispatch") {
    return receive(requestId, parent, parent)("abort")
  }
  const timeout = new DOMException("The operation was aborted due to timeout", "TimeoutError")
  const scope = timedScope(parent, timeoutMs, timeout)
  const complete = receive(requestId, scope.signal, parent)
  try {
    const cancel = scope.cancellation(() => complete("abort"))
    const pending = broker.request(request, scope.signal)
    void pending.catch(() => undefined)
    const result = Promise.resolve(pending).then(
      value => complete("value", value), error => complete("reject", error),
    )
    return Promise.race([cancel, result]).catch(error => complete("throw", error)).finally(scope.close)
  } catch (cause) {
    try { return complete("throw", cause) }
    finally { scope.close() }
  }
}
