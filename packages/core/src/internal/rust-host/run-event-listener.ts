import type { RuntimeResources } from "../../platform/resources.ts"
import type {
  RuntimeAgentRunEvent, RuntimeAgentRunHandle, RuntimeAgentInvocationOptions,
} from "../../composition/agent/types.ts"
import { AgentSdkError } from "../../errors/agent-sdk-error.ts"
import { diagnosticCause, runtimeFailure } from "../../composition/agent/session-results.ts"
import { atDeadline, BoundaryFailure } from "./run-deadline.ts"

interface Observation {
  resources: RuntimeResources
  timeout: number
  report: boolean
  code: string
  message: string
}

type Listener = NonNullable<RuntimeAgentInvocationOptions["onEvent"]>

async function observe(handle: RuntimeAgentRunHandle, plan: Observation, listener: Listener,
  event: RuntimeAgentRunEvent) {
  const deadline = plan.resources.platform.monotonicNow() + plan.timeout
  try {
    await atDeadline(plan.resources, deadline, () => listener(event), { sanitizeFailure: diagnosticCause })
  } catch (error) {
    handle.abort()
    const cause = error instanceof BoundaryFailure ? error.cause : undefined
    throw new AgentSdkError(plan.message, plan.code, cause === undefined ? undefined : { cause })
  }
}

/** Consume the iterator in order. On failure, attach the report before AsyncIteratorClose. */
export async function consumeRunEvents(handle: RuntimeAgentRunHandle, options: RuntimeAgentInvocationOptions,
  plan: Observation | undefined) {
  for await (const event of handle) {
    if (!plan) {
      await options.onEvent?.(event)
      continue
    }
    const listener = options.onEvent
    if (listener === undefined) continue
    try { await observe(handle, plan, listener, event) }
    catch (error) {
      if (!plan.report) throw error
      handle.abort()
      throw runtimeFailure(error, await handle.report, plan.code)
    }
  }
}
