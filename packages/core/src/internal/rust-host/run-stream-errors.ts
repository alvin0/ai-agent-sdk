import { AgentRunError } from "../../agent/accounting/error.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"

export function rejectedReport(error: unknown) {
  if (error instanceof AgentRunError) return error.report
  throw error
}

export function consumerStopped() {
  return new Error("agent event consumer stopped")
}

export function abortFailure(reason: unknown) {
  const code = diagnosticErrorCode(reason)
  const error = new Error("Agent run was aborted")
  return code === undefined ? error : Object.assign(error, { code })
}

export function sealFailure() {
  const reason = new Error("Runtime close sealed an unsettled agent run")
  return Object.assign(reason, { code: "RUNTIME_OPERATION_ABORTED" })
}

export async function* unavailable(message: string): AsyncGenerator<AgentRunEvent> {
  throw new Error(message)
}
