import type { RunCapabilities } from "./run-capabilities.ts"
import type { Completion } from "./run-protocol.ts"
import type { toolFaultSink } from "./run-engine-tools.ts"

// These fallbacks still depend on the live continuation and its owner.
export function policyLifecycle(direct: RunCapabilities | undefined) {
  if (direct?.lifecycle === undefined) return undefined
  return {
    registration: direct.lifecycle,
    ...(direct.lifecycleIdentity ?? { conversationId: direct.conversationId, runId: direct.runId }),
  }
}

export function failureReceipt(fault: ReturnType<typeof toolFaultSink>, id: number, cause: unknown): Completion {
  const { error, diagnostic } = fault(cause)
  return { kind: "failure", id, error, diagnostic }
}
